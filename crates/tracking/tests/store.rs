//! The model store: imports, selections, settings on disk, and the axis availability table.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use calib::ItemCalib;
use tracking::adapter::{Availability, ModelKind, TrackingSlot, axis_availability, items_of_slot};
use tracking::osc::OutputSettings;
use tracking::runtime;
use tracking::store::{
    CheckedModel, MAX_CPU_THREADS, ModelStore, Processor, SlotSettings, StoreError, read_model_file,
};

/// Points the runtime at the DLLs the build fetched. Every test calls this first,
/// since any of them may open a session, and the first call is the one that counts.
fn use_runtime_dlls() {
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }
}

/// The path of a fixture model.
fn fixture_path(name: &str) -> PathBuf {
    use_runtime_dlls();

    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The bytes of a fixture model.
fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);

    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A folder for one test, removed when the test ends, even when it fails.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("lunatrack-store-{}-{count}", std::process::id()));

        // A folder left by an earlier run with the same id must not leak into this test.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create the test folder");

        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    /// The state and models folders under this one.
    fn folders(&self) -> (PathBuf, PathBuf) {
        (self.0.join("state"), self.0.join("models"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A checked file without a version, as all but released LunaTrack-LEAP models are.
fn unversioned(bytes: Vec<u8>) -> CheckedModel {
    CheckedModel {
        bytes,
        version: None,
    }
}

/// Opens a store on fresh folders.
fn store_in(dir: &TempDir) -> ModelStore {
    let (state, models) = dir.folders();

    ModelStore::load(&state, &models)
}

// A file of another type is refused, and the message says what the file has instead.
#[test]
fn wrong_type_is_refused_with_its_message() {
    let error = read_model_file(&fixture_path("leap.onnx"), ModelKind::BabbleFace)
        .expect_err("a LEAP file is not a face model");

    assert!(matches!(error, StoreError::Refused(_)));
    assert!(
        error
            .to_string()
            .starts_with("this file isn't a Babble face model"),
        "{error}"
    );
}

// The size is checked before any byte is read, so a sparse file this large is refused at once.
#[test]
fn oversize_file_is_refused_before_reading() {
    let dir = TempDir::new();
    let path = dir.path().join("huge.onnx");
    let size = tracking::store::MAX_MODEL_BYTES + 1;

    File::create(&path)
        .and_then(|file| file.set_len(size))
        .expect("make a sparse file");

    let error = read_model_file(&path, ModelKind::BabbleFace).expect_err("too big");

    assert!(matches!(error, StoreError::TooBig { size: found } if found == size));
}

// Weights kept in another file are refused, since they could be read from this PC.
#[test]
fn external_data_is_refused() {
    let error = read_model_file(
        &fixture_path("external_weights.onnx"),
        ModelKind::BabbleFace,
    )
    .expect_err("external weights");

    assert!(matches!(error, StoreError::Refused(_)));
}

// A custom operator would run code from outside ONNX Runtime, so the file is refused.
#[test]
fn custom_operator_is_refused() {
    let error = read_model_file(&fixture_path("custom_operator.onnx"), ModelKind::EtvrNext)
        .expect_err("custom operator");

    assert!(matches!(error, StoreError::Refused(_)));
}

// A right file is read back whole, so what is stored is what was checked.
#[test]
fn right_type_is_read_whole() {
    let model = read_model_file(&fixture_path("face.onnx"), ModelKind::BabbleFace)
        .expect("a face model is accepted");

    assert_eq!(model.bytes, fixture("face.onnx"));
}

// Only a file that calls itself LunaTrack-LEAP has a version to compare with its releases.
#[test]
fn version_is_read_from_a_released_leap_model_only() {
    let version = |name: &str| {
        read_model_file(&fixture_path(name), ModelKind::EtvrLeap)
            .expect("a LEAP model is accepted")
            .version
    };

    assert_eq!(version("leap_release.onnx").as_deref(), Some("1.2.0"));
    assert_eq!(version("leap_other_release.onnx"), None);
    assert_eq!(version("leap.onnx"), None);
}

// The version stays with the model, and a model stored before there was one still loads.
#[test]
fn version_is_kept_and_may_be_missing() {
    let dir = TempDir::new();
    let (state, models) = dir.folders();
    let mut store = store_in(&dir);

    let model = read_model_file(&fixture_path("leap_release.onnx"), ModelKind::EtvrLeap)
        .expect("a LEAP model is accepted");
    store
        .add(&model, ModelKind::EtvrLeap, "leap_release.onnx")
        .expect("add");

    let stored = |store: &ModelStore| store.settings().models[0].version.clone();
    assert_eq!(
        stored(&ModelStore::load(&state, &models)).as_deref(),
        Some("1.2.0")
    );

    let path = state.join("tracking.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("read")).expect("JSON");
    settings["models"][0]
        .as_object_mut()
        .expect("a model")
        .remove("version");
    fs::write(&path, settings.to_string()).expect("write");

    assert_eq!(stored(&ModelStore::load(&state, &models)), None);
}

// Adding writes the file, and the first model of a slot is selected for it.
#[test]
fn add_writes_the_file_and_selects_an_empty_slot() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let bytes = fixture("face.onnx");

    let entry = store
        .add(
            &unversioned(bytes.clone()),
            ModelKind::BabbleFace,
            "face.onnx",
        )
        .expect("add");

    let (_, models) = dir.folders();
    assert_eq!(
        fs::read(models.join(format!("{}.onnx", entry.id))).expect("stored file"),
        bytes
    );
    assert_eq!(store.selected(TrackingSlot::Face), Some(&entry));
    assert_eq!(entry.size_bytes, bytes.len() as u64);
    assert_eq!(entry.file_name, "face.onnx");
}

// A second model doesn't take over a slot that already has one.
#[test]
fn add_keeps_an_existing_selection() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let bytes = fixture("face.onnx");

    let first = store
        .add(&unversioned(bytes.clone()), ModelKind::BabbleFace, "a.onnx")
        .expect("add");
    let second = store
        .add(&unversioned(bytes.clone()), ModelKind::BabbleFace, "b.onnx")
        .expect("add");

    assert_ne!(first.id, second.id);
    assert_eq!(store.selected(TrackingSlot::Face), Some(&first));
    assert_eq!(store.settings().models.len(), 2);
}

// Two files with one stem get distinct names, so the list can show them apart.
#[test]
fn duplicate_names_get_a_number() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let bytes = fixture("face.onnx");

    let names: Vec<String> = (0..3)
        .map(|_| {
            store
                .add(
                    &unversioned(bytes.clone()),
                    ModelKind::BabbleFace,
                    "model.onnx",
                )
                .expect("add")
                .name
        })
        .collect();

    assert_eq!(names, ["model", "model (2)", "model (3)"]);
}

// Removing a model clears the slot that selected it and deletes its file.
#[test]
fn remove_clears_the_selection_and_the_file() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let entry = store
        .add(
            &unversioned(fixture("face.onnx")),
            ModelKind::BabbleFace,
            "face.onnx",
        )
        .expect("add");

    store.remove(&entry.id).expect("remove");

    let (_, models) = dir.folders();
    assert!(!models.join(format!("{}.onnx", entry.id)).exists());
    assert_eq!(store.selected(TrackingSlot::Face), None);
    assert_eq!(store.slot_settings(TrackingSlot::Face).model_id, None);
    assert!(store.settings().models.is_empty());
}

// A model can't be selected for a slot it doesn't run in, and an unknown id is refused.
#[test]
fn select_refuses_wrong_slot_and_unknown_id() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let face = store
        .add(
            &unversioned(fixture("face.onnx")),
            ModelKind::BabbleFace,
            "face.onnx",
        )
        .expect("add");

    assert!(matches!(
        store.select(TrackingSlot::Eye, Some(&face.id)),
        Err(StoreError::WrongSlot)
    ));
    assert!(matches!(
        store.select(TrackingSlot::Face, Some("no-such-model")),
        Err(StoreError::UnknownModel)
    ));
    assert_eq!(store.selected(TrackingSlot::Face), Some(&face));
}

/// A store with two face models: the first in the face slot, the second free.
fn store_with_two_faces(dir: &TempDir) -> (ModelStore, String, String) {
    let mut store = store_in(dir);
    let mut add = |name: &str| {
        store
            .add(
                &unversioned(fixture("face.onnx")),
                ModelKind::BabbleFace,
                name,
            )
            .expect("add")
            .id
    };

    let face = add("new.onnx");
    let cheek = add("previous.onnx");

    (store, face, cheek)
}

// The cheek puff model is another face model than the slot's own, and is kept on disk.
#[test]
fn cheek_model_is_another_face_model() {
    let dir = TempDir::new();
    let (mut store, face, cheek) = store_with_two_faces(&dir);
    let leap = store
        .add(
            &unversioned(fixture("leap.onnx")),
            ModelKind::EtvrLeap,
            "leap.onnx",
        )
        .expect("add");

    assert!(store.read_cheek().is_none());
    assert!(matches!(
        store.select_cheek(Some(&face)),
        Err(StoreError::SameModel)
    ));
    assert!(matches!(
        store.select_cheek(Some(&leap.id)),
        Err(StoreError::WrongSlot)
    ));
    assert!(matches!(
        store.select_cheek(Some("no-such-model")),
        Err(StoreError::UnknownModel)
    ));

    store.select_cheek(Some(&cheek)).expect("select");

    let (state, models) = dir.folders();
    let mut reloaded = ModelStore::load(&state, &models);

    assert_eq!(reloaded.settings().cheek_model_id.as_deref(), Some(&*cheek));
    assert_eq!(
        reloaded.read_cheek().expect("a file").expect("its bytes"),
        fixture("face.onnx")
    );

    reloaded.select_cheek(None).expect("clear");
    assert_eq!(reloaded.settings().cheek_model_id, None);
}

// The cheek puff model is cleared when it is removed, or becomes the face slot's own.
#[test]
fn cheek_model_is_cleared_when_it_can_no_longer_be_one() {
    let dir = TempDir::new();
    let (mut store, face, cheek) = store_with_two_faces(&dir);

    store.select_cheek(Some(&cheek)).expect("select");
    store
        .select(TrackingSlot::Face, Some(&cheek))
        .expect("select");
    assert_eq!(store.settings().cheek_model_id, None);

    store.select_cheek(Some(&face)).expect("select");
    store.remove(&face).expect("remove");
    assert_eq!(store.settings().cheek_model_id, None);
}

// A cheek puff model on disk that is the face slot's own is dropped on load.
#[test]
fn invalid_stored_cheek_model_is_cleared_on_load() {
    let dir = TempDir::new();
    let (_, face, _) = store_with_two_faces(&dir);
    let (state, models) = dir.folders();

    let path = state.join("tracking.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("JSON");
    json["cheekModelId"] = face.into();
    fs::write(&path, json.to_string()).expect("write");

    assert_eq!(
        ModelStore::load(&state, &models).settings().cheek_model_id,
        None
    );
}

// Processor and threads are kept across a reload, so the app starts as the user left it.
#[test]
fn settings_survive_a_reload() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let entry = store
        .add(
            &unversioned(fixture("face.onnx")),
            ModelKind::BabbleFace,
            "face.onnx",
        )
        .expect("add");

    store
        .set_options(TrackingSlot::Face, Processor::Gpu, 4)
        .expect("options");

    let (state, models) = dir.folders();
    let reloaded = ModelStore::load(&state, &models);

    assert_eq!(reloaded.selected(TrackingSlot::Face), Some(&entry));
    assert_eq!(
        reloaded.slot_settings(TrackingSlot::Face),
        &SlotSettings {
            model_id: Some(entry.id),
            processor: Processor::Gpu,
            cpu_threads: 4,
        }
    );
}

// A settings file that can't be read is set aside, and the defaults take over.
#[test]
fn corrupt_settings_are_set_aside() {
    let dir = TempDir::new();
    let (state, models) = dir.folders();
    fs::create_dir_all(&state).expect("state folder");
    fs::write(state.join("tracking.json"), "{ not json").expect("write");

    let store = ModelStore::load(&state, &models);

    assert!(store.settings().models.is_empty());
    assert_eq!(
        store.slot_settings(TrackingSlot::Eye),
        &SlotSettings::default()
    );
    assert!(state.join("tracking.json.corrupt").exists());
    assert!(!state.join("tracking.json").exists());
}

// A selection naming a model that isn't in the list is cleared on load, not kept as a dead link.
#[test]
fn selection_of_an_unknown_model_is_cleared_on_load() {
    let dir = TempDir::new();
    let (state, models) = dir.folders();
    fs::create_dir_all(&state).expect("state folder");
    fs::write(
        state.join("tracking.json"),
        r#"{"face": {"modelId": "gone", "processor": "cpu", "cpuThreads": 2}}"#,
    )
    .expect("write");

    let store = ModelStore::load(&state, &models);

    assert_eq!(store.selected(TrackingSlot::Face), None);
    assert_eq!(store.slot_settings(TrackingSlot::Face).model_id, None);
    assert_eq!(store.slot_settings(TrackingSlot::Face).cpu_threads, 2);
}

// Threads outside the allowed range are clamped, both when set and when loaded.
#[test]
fn threads_are_clamped() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);

    store
        .set_options(TrackingSlot::Eye, Processor::Cpu, 99)
        .expect("options");
    assert_eq!(
        store.slot_settings(TrackingSlot::Eye).cpu_threads,
        MAX_CPU_THREADS
    );

    store
        .set_options(TrackingSlot::Eye, Processor::Cpu, 0)
        .expect("options");
    assert_eq!(store.slot_settings(TrackingSlot::Eye).cpu_threads, 1);

    let (state, models) = dir.folders();
    fs::create_dir_all(&state).expect("state folder");
    fs::write(
        state.join("tracking.json"),
        r#"{"eye": {"cpuThreads": 50}}"#,
    )
    .expect("write");

    let reloaded = ModelStore::load(&state, &models);
    assert_eq!(
        reloaded.slot_settings(TrackingSlot::Eye).cpu_threads,
        MAX_CPU_THREADS
    );
}

// Fields this version doesn't know are ignored, and missing ones take their defaults.
#[test]
fn unknown_and_missing_fields_are_fine() {
    let dir = TempDir::new();
    let (state, models) = dir.folders();
    fs::create_dir_all(&state).expect("state folder");
    fs::write(
        state.join("tracking.json"),
        r#"{"someFutureField": [1, 2], "face": {"processor": "gpu", "futureOption": true}}"#,
    )
    .expect("write");

    let store = ModelStore::load(&state, &models);

    assert_eq!(
        store.slot_settings(TrackingSlot::Face),
        &SlotSettings {
            model_id: None,
            processor: Processor::Gpu,
            cpu_threads: 1,
        }
    );
    assert_eq!(
        store.slot_settings(TrackingSlot::Eye),
        &SlotSettings::default()
    );
    assert!(!state.join("tracking.json.corrupt").exists());
}

// Each axis reads its values from its own slot, and says why when it can't.
#[test]
fn axis_availability_gives_all_four_results() {
    let rows = |eye, face| axis_availability(eye, face);
    let find = |rows: &[(&tracking::axes::AxisDef, Availability)], item: &str, side: &str| {
        rows.iter()
            .find(|(def, _)| def.item == item && def.side == side)
            .map(|(_, availability)| *availability)
            .expect("row in the registry")
    };

    // A face model running gives the face axes; LEAP gives gaze but not brow.
    let running = rows(
        Some((ModelKind::EtvrLeap, true)),
        Some((ModelKind::BabbleFace, true)),
    );
    assert_eq!(find(&running, "jaw_open", "center"), Availability::Provided);
    assert_eq!(find(&running, "gaze", "left"), Availability::Provided);
    assert_eq!(find(&running, "brow", "left"), Availability::NotProvided);

    // With the face slot empty, its axes have no model.
    let empty_face = rows(Some((ModelKind::EtvrLeap, true)), None);
    assert_eq!(
        find(&empty_face, "jaw_open", "center"),
        Availability::NoModel
    );

    // A model that is still loading or has failed gives its axes as not running.
    let loading = rows(Some((ModelKind::EtvrLeap, false)), None);
    assert_eq!(find(&loading, "gaze", "left"), Availability::NotRunning);
}

/// A calibration with one recognisable value, to tell apart in the stash.
fn calib_marked(lr_sync: f32) -> BTreeMap<String, ItemCalib> {
    let item = ItemCalib {
        lr_sync,
        ..ItemCalib::default()
    };

    BTreeMap::from([("eyelid".to_owned(), item)])
}

// The calibration type of each slot and the stash of the other type survive a
// reload, and the stash is keyed by the type's name in the file.
#[test]
fn calibration_stash_survives_a_reload() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let leap_values = calib_marked(0.25);

    store
        .adopt_calibration(TrackingSlot::Eye, ModelKind::EtvrLeap)
        .expect("the first model adopts the calibration");
    store
        .finish_switch(
            TrackingSlot::Eye,
            ModelKind::EtvrLeap,
            leap_values.clone(),
            ModelKind::EtvrNext,
        )
        .expect("switch to NEXT");

    let (state, models) = dir.folders();
    let reloaded = ModelStore::load(&state, &models);
    let text = fs::read_to_string(state.join("tracking.json")).expect("settings file");

    assert_eq!(
        reloaded.calibrated(TrackingSlot::Eye),
        Some(ModelKind::EtvrNext)
    );
    assert_eq!(reloaded.calibrated(TrackingSlot::Face), None);
    assert_eq!(reloaded.stashed(ModelKind::EtvrLeap), Some(&leap_values));
    assert_eq!(reloaded.stashed(ModelKind::EtvrNext), None);
    assert!(text.contains("\"etvrLeap\": {"), "{text}");
}

// The one-time LEAP gaze clearing drops only the saved gaze of LEAP, keeps its
// eyelid, and records that it ran, and the record survives a reload.
#[test]
fn leap_gaze_sign_clearing_drops_only_the_saved_gaze() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let leap_values = BTreeMap::from([
        ("gaze".to_owned(), ItemCalib::default()),
        ("eyelid".to_owned(), ItemCalib::default()),
    ]);

    store
        .adopt_calibration(TrackingSlot::Eye, ModelKind::EtvrLeap)
        .expect("the first model adopts the calibration");
    store
        .finish_switch(
            TrackingSlot::Eye,
            ModelKind::EtvrLeap,
            leap_values,
            ModelKind::EtvrNext,
        )
        .expect("switch to NEXT");

    assert!(store.finish_leap_gaze_sign().expect("clearing"));
    assert!(store.settings().leap_gaze_sign);
    assert!(
        store
            .stashed(ModelKind::EtvrLeap)
            .is_some_and(|items| { items.contains_key("eyelid") && !items.contains_key("gaze") })
    );

    let (state, models) = dir.folders();
    let reloaded = ModelStore::load(&state, &models);

    assert!(reloaded.settings().leap_gaze_sign);
    assert!(reloaded.stashed(ModelKind::EtvrLeap).is_some());

    // A second run has nothing left to drop.
    let mut again = reloaded;
    assert!(!again.finish_leap_gaze_sign().expect("clearing"));
}

// Switching back to a type takes its saved calibration out of the stash, because
// its values are live again, and the type left behind is saved in its place.
#[test]
fn switching_back_moves_the_stash() {
    // Property: after LEAP -> NEXT -> LEAP the NEXT calibration is stashed and
    // the LEAP stash is gone.
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let next_values = calib_marked(0.5);

    store
        .adopt_calibration(TrackingSlot::Eye, ModelKind::EtvrLeap)
        .expect("adopts");
    store
        .finish_switch(
            TrackingSlot::Eye,
            ModelKind::EtvrLeap,
            calib_marked(0.25),
            ModelKind::EtvrNext,
        )
        .expect("to NEXT");
    store
        .finish_switch(
            TrackingSlot::Eye,
            ModelKind::EtvrNext,
            next_values.clone(),
            ModelKind::EtvrLeap,
        )
        .expect("back to LEAP");

    assert_eq!(
        store.calibrated(TrackingSlot::Eye),
        Some(ModelKind::EtvrLeap)
    );
    assert_eq!(store.stashed(ModelKind::EtvrLeap), None);
    assert_eq!(store.stashed(ModelKind::EtvrNext), Some(&next_values));
}

// A calibration can only belong to a type of its own slot.
#[test]
fn calibration_kinds_must_match_their_slot() {
    // Property: the face model can't own the eye slot's calibration, and nothing changes.
    let dir = TempDir::new();
    let mut store = store_in(&dir);

    assert!(matches!(
        store.adopt_calibration(TrackingSlot::Eye, ModelKind::BabbleFace),
        Err(StoreError::WrongSlot)
    ));
    assert!(matches!(
        store.finish_switch(
            TrackingSlot::Eye,
            ModelKind::EtvrLeap,
            BTreeMap::new(),
            ModelKind::BabbleFace,
        ),
        Err(StoreError::WrongSlot)
    ));
    assert_eq!(store.calibrated(TrackingSlot::Eye), None);
    assert_eq!(store.stashed(ModelKind::EtvrLeap), None);
}

// The eye and face slots own disjoint sets of items, each with the eye or face axes.
#[test]
fn items_of_each_slot_are_disjoint_and_nonempty() {
    // Property: gaze and eyelid belong to the eye slot, jaw_open to the face slot,
    // and no item is in both.
    let eye = items_of_slot(TrackingSlot::Eye);
    let face = items_of_slot(TrackingSlot::Face);

    assert!(eye.contains(&"gaze") && eye.contains(&"eyelid"));
    assert!(face.contains(&"jaw_open"));
    assert!(eye.iter().all(|item| !face.contains(item)));
    assert_eq!(
        eye.len(),
        eye.iter().collect::<std::collections::BTreeSet<_>>().len()
    );
}

// Output settings are saved with the other settings, and come back as they were.
#[test]
fn output_settings_survive_a_reload() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let output = OutputSettings {
        enabled: true,
        host: "10.0.0.2".to_owned(),
        port: 9000,
        prefix: "/tracking".to_owned(),
    };

    store.set_output(output.clone()).expect("output");

    let (state, models) = dir.folders();
    let reloaded = ModelStore::load(&state, &models);

    assert_eq!(reloaded.settings().output, output);
}

// A stored output that fails the checks becomes the defaults, so a bad address is never sent to on start.
#[test]
fn invalid_stored_output_becomes_the_default() {
    let dir = TempDir::new();
    let (state, models) = dir.folders();
    fs::create_dir_all(&state).expect("state folder");
    fs::write(
        state.join("tracking.json"),
        r#"{"output": {"enabled": true, "host": "127.0.0.1", "port": 0, "prefix": ""}}"#,
    )
    .expect("write");

    let store = ModelStore::load(&state, &models);

    assert_eq!(store.settings().output, OutputSettings::default());
}

// The one-time LEAP eyelid clearing drops only the saved eyelid of LEAP and records
// that it ran.
#[test]
fn leap_lid_ratio_clearing_drops_only_the_saved_eyelid() {
    let dir = TempDir::new();
    let mut store = store_in(&dir);
    let leap_values = BTreeMap::from([
        ("gaze".to_owned(), ItemCalib::default()),
        ("eyelid".to_owned(), ItemCalib::default()),
    ]);

    store
        .adopt_calibration(TrackingSlot::Eye, ModelKind::EtvrLeap)
        .expect("the first model adopts the calibration");
    store
        .finish_switch(
            TrackingSlot::Eye,
            ModelKind::EtvrLeap,
            leap_values,
            ModelKind::EtvrNext,
        )
        .expect("switch to NEXT");

    assert!(store.finish_leap_lid_ratio().expect("clearing"));
    assert!(store.settings().leap_lid_ratio);
    assert!(
        store
            .stashed(ModelKind::EtvrLeap)
            .is_some_and(|items| { items.contains_key("gaze") && !items.contains_key("eyelid") })
    );
    assert!(!store.finish_leap_lid_ratio().expect("clearing"));
}
