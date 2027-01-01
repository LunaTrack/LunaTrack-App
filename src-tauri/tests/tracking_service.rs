//! The app's side of tracking: camera crops as models read them, and the model
//! commands' service: imports, selections, settings and failures.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use calib::{AxisParams, Domain};
use lunatrack_lib::calibration::{CalibrationEdit, CalibrationService};
use lunatrack_lib::settings::CameraCrop;
use lunatrack_lib::tracking::{LandmarksView, TrackingService, crop_of, landmark_changes};
use serde_json::{Value, json};
use tracking::adapter::{ModelKind, TrackingSlot};
use tracking::osc::OutputSettings;
use tracking::worker::Landmarks;

fn default_crops() -> [CameraCrop; 3] {
    Default::default()
}

/// Points the runtime at the DLLs that `build.rs` copies to `runtime/`. Test binaries
/// run from `deps/`, where the DLLs are not, and `TRACKING_RUNTIME_DIR` is set only for
/// the tracking crate itself, so this crate has to name the folder.
fn use_runtime_dlls() {
    tracking::runtime::set_library_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime"));
}

/// A model in the tracking crate's fixtures.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/tracking/tests/fixtures")
        .join(name)
}

/// The state folder and the models folder of one test, removed when the test ends.
struct Folders(PathBuf);

impl Folders {
    fn new() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lunatrack-tracking-{}-{count}", std::process::id()));

        // A folder left by an earlier run with the same id must not leak into this test.
        let _ = fs::remove_dir_all(&root);

        Self(root)
    }

    fn state(&self) -> PathBuf {
        self.0.join("state")
    }

    fn models(&self) -> PathBuf {
        self.0.join("models")
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A service on `folders`, started as the app starts it.
fn started(folders: &Folders) -> TrackingService {
    started_with(folders, &calibration_at(folders))
}

/// A service on `folders` started against `calibration`, which the one-time NEXT eyelid
/// clearing may reset.
fn started_with(folders: &Folders, calibration: &CalibrationService) -> TrackingService {
    use_runtime_dlls();

    let service = TrackingService::new(&default_crops(), &folders.state());
    service.start(folders.models(), calibration);

    service
}

/// The calibration service on the state folder of `folders`, as the app opens it.
fn calibration_at(folders: &Folders) -> CalibrationService {
    CalibrationService::new(&folders.state())
}

/// Writes `tracking.json` of `folders` as an older version of the app left it.
fn write_tracking_json(folders: &Folders, settings: &Value) {
    fs::create_dir_all(folders.state()).expect("the state folder");
    fs::write(folders.state().join("tracking.json"), settings.to_string()).expect("write");
}

/// The `tracking.json` of `folders` as it is on disk now.
fn saved_tracking(folders: &Folders) -> Value {
    let text = fs::read_to_string(folders.state().join("tracking.json")).expect("read");

    serde_json::from_str(&text).expect("JSON")
}

/// Sets the live gaze's left x range, which a test uses to tell whether it was reset.
fn set_gaze_range(calibration: &CalibrationService, range: [f32; 2]) {
    let params = AxisParams {
        range,
        ..AxisParams::default_for(Domain::Signed)
    };

    calibration
        .edit(
            CalibrationEdit::Axis {
                item: "gaze".to_owned(),
                side: "left".to_owned(),
                axis: "x".to_owned(),
                params,
            },
            true,
        )
        .expect("edit");
}

/// The live left x range of gaze.
fn gaze_range(calibration: &CalibrationService) -> [f32; 2] {
    calibration.calibration().items["gaze"].sides["left"].axes["x"].range
}

/// The left x range of gaze when nothing was set.
fn default_gaze_range() -> [f32; 2] {
    AxisParams::default_for(Domain::Signed).range
}

/// Sets the live eyelid's L/R sync, which a test uses to tell whether it was reset.
fn set_eyelid_sync(calibration: &CalibrationService, value: f32) {
    calibration
        .edit(
            CalibrationEdit::LrSync {
                item: "eyelid".to_owned(),
                value,
            },
            true,
        )
        .expect("edit");
}

/// A saved LEAP calibration with a gaze and an eyelid, in the stash of the type.
fn stashed_leap_settings(calibrated_eye: &str) -> Value {
    json!({
        "calibrated": { "eye": calibrated_eye },
        "calibrationStash": {
            "etvrLeap": {
                "gaze": { "lrSync": 0.5, "sides": {} },
                "eyelid": { "lrSync": 0.25, "sides": {} }
            }
        }
    })
}

/// A saved NEXT calibration with an eyelid and a brow, in the stash of the type.
fn stashed_next_settings(calibrated_eye: &str) -> Value {
    json!({
        "calibrated": { "eye": calibrated_eye },
        "calibrationStash": {
            "etvrNext": {
                "eyelid": { "lrSync": 0.5, "sides": {} },
                "brow": { "lrSync": 0.25, "sides": {} }
            }
        }
    })
}

// The NEXT eyelid calibration is cleared once, and the live one with it while NEXT is
// the calibrated type. A later start doesn't clear again.
#[test]
fn the_next_eyelid_calibration_is_cleared_once() {
    let folders = Folders::new();
    write_tracking_json(&folders, &stashed_next_settings("etvrNext"));

    let calibration = calibration_at(&folders);
    set_eyelid_sync(&calibration, 0.7);

    let first = started_with(&folders, &calibration);
    let state = json(&first);
    assert_eq!(state["eyelidReset"], true);
    assert_eq!(calibration.calibration().items["eyelid"].lr_sync, 0.0);

    // The stash loses its eyelid, keeps its brow, and the flag is saved.
    let saved = saved_tracking(&folders);
    assert_eq!(saved["nextLidSqueeze"], true);
    assert!(
        saved["calibrationStash"]["etvrNext"]
            .get("eyelid")
            .is_none()
    );
    assert_eq!(
        saved["calibrationStash"]["etvrNext"]["brow"]["lrSync"],
        0.25
    );
    first.shutdown();

    // A value set after the clearing survives the next start.
    set_eyelid_sync(&calibration, 0.9);
    let second = started_with(&folders, &calibration);

    assert_eq!(json(&second)["eyelidReset"], false);
    assert_eq!(calibration.calibration().items["eyelid"].lr_sync, 0.9);
    second.shutdown();
}

// When another type is calibrated, the live eyelid stays, but the saved NEXT eyelid is
// still dropped, and the run reports it.
#[test]
fn a_leap_calibration_keeps_its_live_eyelid() {
    let folders = Folders::new();
    let mut settings = stashed_next_settings("etvrLeap");
    // The LEAP eyelid clearing would reset the live eyelid; this is about NEXT's.
    settings["leapLidRatio"] = json!(true);
    write_tracking_json(&folders, &settings);

    let calibration = calibration_at(&folders);
    set_eyelid_sync(&calibration, 0.7);

    let service = started_with(&folders, &calibration);

    assert_eq!(json(&service)["eyelidReset"], true);
    assert_eq!(calibration.calibration().items["eyelid"].lr_sync, 0.7);
    assert!(
        saved_tracking(&folders)["calibrationStash"]["etvrNext"]
            .get("eyelid")
            .is_none()
    );

    service.shutdown();
}

// A fresh install has nothing to clear: the flag is recorded, and nothing is reported.
#[test]
fn a_fresh_install_records_the_change_without_reporting_it() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);

    let service = started_with(&folders, &calibration);

    assert_eq!(json(&service)["eyelidReset"], false);
    assert_eq!(saved_tracking(&folders)["nextLidSqueeze"], true);

    service.shutdown();
}

// The LEAP gaze calibration is cleared once for the sign change, and the live one with it
// while LEAP is the calibrated type. A later start doesn't clear again.
#[test]
fn the_leap_gaze_calibration_is_cleared_once() {
    let folders = Folders::new();
    let mut settings = stashed_leap_settings("etvrLeap");
    // The LEAP eyelid clearing has its own test.
    settings["leapLidRatio"] = json!(true);
    write_tracking_json(&folders, &settings);

    let calibration = calibration_at(&folders);
    set_gaze_range(&calibration, [-0.5, 0.5]);

    let first = started_with(&folders, &calibration);
    assert_eq!(json(&first)["gazeReset"], true);
    assert_eq!(gaze_range(&calibration), default_gaze_range());

    // The stash loses its gaze, keeps its eyelid, and the flag is saved.
    let saved = saved_tracking(&folders);
    assert_eq!(saved["leapGazeSign"], true);
    assert!(saved["calibrationStash"]["etvrLeap"].get("gaze").is_none());
    assert_eq!(
        saved["calibrationStash"]["etvrLeap"]["eyelid"]["lrSync"],
        0.25
    );
    first.shutdown();

    // A value set after the clearing survives the next start.
    set_gaze_range(&calibration, [-0.9, 0.9]);
    let second = started_with(&folders, &calibration);

    assert_eq!(json(&second)["gazeReset"], false);
    assert_eq!(gaze_range(&calibration), [-0.9, 0.9]);
    second.shutdown();
}

// The LEAP eyelid calibration is cleared once for the lid ratio, and the live one with
// it while LEAP is the calibrated type. The saved LEAP gaze stays.
#[test]
fn the_leap_eyelid_calibration_is_cleared_once() {
    let folders = Folders::new();
    let mut settings = stashed_leap_settings("etvrLeap");
    settings["leapGazeSign"] = json!(true);
    write_tracking_json(&folders, &settings);

    let calibration = calibration_at(&folders);
    set_eyelid_sync(&calibration, 0.7);

    let first = started_with(&folders, &calibration);
    assert_eq!(json(&first)["eyelidReset"], true);
    assert_eq!(calibration.calibration().items["eyelid"].lr_sync, 0.0);

    let saved = saved_tracking(&folders);
    assert_eq!(saved["leapLidRatio"], true);
    assert!(
        saved["calibrationStash"]["etvrLeap"]
            .get("eyelid")
            .is_none()
    );
    assert_eq!(saved["calibrationStash"]["etvrLeap"]["gaze"]["lrSync"], 0.5);
    first.shutdown();

    // A value set after the clearing survives the next start.
    set_eyelid_sync(&calibration, 0.9);
    let second = started_with(&folders, &calibration);

    assert_eq!(json(&second)["eyelidReset"], false);
    assert_eq!(calibration.calibration().items["eyelid"].lr_sync, 0.9);
    second.shutdown();
}

// When another type is calibrated, the live gaze stays, but the saved LEAP gaze is still
// dropped, and the run reports it.
#[test]
fn a_saved_leap_gaze_is_dropped_while_another_type_is_calibrated() {
    let folders = Folders::new();
    write_tracking_json(&folders, &stashed_leap_settings("etvrNext"));

    let calibration = calibration_at(&folders);
    set_gaze_range(&calibration, [-0.5, 0.5]);

    let service = started_with(&folders, &calibration);

    assert_eq!(json(&service)["gazeReset"], true);
    assert_eq!(gaze_range(&calibration), [-0.5, 0.5]);
    assert!(
        saved_tracking(&folders)["calibrationStash"]["etvrLeap"]
            .get("gaze")
            .is_none()
    );

    service.shutdown();
}

/// The service's state as JSON, which is what the frontend receives.
fn json(service: &TrackingService) -> Value {
    serde_json::to_value(service.state()).expect("the state as JSON")
}

/// Polls the state until `done` holds. Fails with the last state after five seconds.
fn wait_for(service: &TrackingService, done: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);

    loop {
        let state = json(service);
        if done(&state) {
            return state;
        }

        assert!(
            Instant::now() < deadline,
            "the state never got there: {state}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The availability one axis row has in the state.
fn availability<'a>(state: &'a Value, item: &str, side: &str) -> Option<&'a str> {
    let row = state["axes"]
        .as_array()?
        .iter()
        .find(|row| row["item"] == item && row["side"] == side)?;

    row["availability"].as_str()
}

/// The id of the first model in a state, which is the one a test imported.
fn first_model_id(state: &Value) -> String {
    state["models"][0]["id"]
        .as_str()
        .expect("an imported model has an id")
        .to_owned()
}

/// The keys of a JSON object, as a sorted set for comparing.
fn keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

// A crop reaches the model with the same five values the settings hold.
#[test]
fn crop_passes_through() {
    let crop = crop_of(&CameraCrop {
        center_x: 40.0,
        center_y: 50.0,
        width: 60.0,
        height: 70.0,
        angle_deg: -30.0,
    });

    assert_eq!(
        (
            crop.center_x,
            crop.center_y,
            crop.width,
            crop.height,
            crop.angle_deg
        ),
        (40.0, 50.0, 60.0, 70.0, -30.0)
    );
}

// A service whose threads never started, as in the failed app state, ends at once.
#[test]
fn shutdown_without_threads_returns() {
    let service = TrackingService::new(&default_crops(), Path::new(""));

    service.shutdown();
}

// A face model imported into an empty slot is selected, and runs on the CPU.
#[test]
fn imported_face_model_runs_on_the_cpu() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);

    service
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");

    let state = wait_for(&service, |state| state["face"]["state"] == "running");
    assert_eq!(state["face"]["provider"], "cpu");

    // The face slot gives jaw openness, and nothing is in the eye slot for gaze.
    assert_eq!(availability(&state, "jaw_open", "center"), Some("provided"));
    assert_eq!(availability(&state, "gaze", "left"), Some("noModel"));

    service.shutdown();
}

// Pausing is reported beside a slot that still runs, and is over after a restart.
#[test]
fn pause_is_reported_and_not_saved() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let first = started(&folders);

    first
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");
    let state = wait_for(&first, |state| state["face"]["state"] == "running");
    assert_eq!(state["paused"], false);

    let paused = serde_json::to_value(first.set_paused(true)).expect("the state as JSON");
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["face"]["state"], "running");
    assert_eq!(
        availability(&paused, "jaw_open", "center"),
        Some("provided")
    );

    first.shutdown();

    let second = started(&folders);
    assert_eq!(json(&second)["paused"], false);

    second.shutdown();
}

// A file of another type is refused with its message, and nothing in the state moves.
#[test]
fn wrong_type_import_leaves_the_state_unchanged() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);
    let before = json(&service);

    let error = service
        .import(&fixture("leap.onnx"), ModelKind::BabbleFace, &calibration)
        .expect_err("a LEAP file is refused as a face model");

    assert!(
        error.starts_with("this file isn't a Babble face model"),
        "{error}"
    );
    assert_eq!(json(&service), before);

    service.shutdown();
}

// Without a state folder the service never starts, so nothing is stored and imports say why.
#[test]
fn service_without_a_state_folder_is_unusable() {
    use_runtime_dlls();

    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = TrackingService::new(&default_crops(), Path::new(""));
    service.start(folders.models(), &calibration);

    assert_eq!(json(&service)["usable"], false);
    assert!(!folders.models().exists());

    let error = service
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect_err("import is refused");

    assert!(error.contains("settings folder"), "{error}");

    service.shutdown();
}

// The selection comes back after a restart, and the model loads without an import.
#[test]
fn selection_survives_a_restart() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);

    let first = started(&folders);
    let imported = first
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");
    let id = first_model_id(&serde_json::to_value(imported).expect("JSON"));
    wait_for(&first, |state| state["face"]["state"] == "running");
    first.shutdown();

    let second = started(&folders);
    let state = wait_for(&second, |state| state["face"]["state"] == "running");
    assert_eq!(state["face"]["modelId"], id.as_str());

    second.shutdown();
}

// Removing the selected model empties its slot, and the model is gone from the list.
#[test]
fn removing_the_selected_model_turns_its_slot_off() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);

    let imported = service
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");
    let id = first_model_id(&serde_json::to_value(imported).expect("JSON"));
    wait_for(&service, |state| state["face"]["state"] == "running");

    let state = serde_json::to_value(service.remove(&id).expect("remove")).expect("JSON");

    assert_eq!(state["face"]["state"], "off");
    assert!(state["face"]["modelId"].is_null());
    assert!(state["models"].as_array().is_some_and(Vec::is_empty));

    service.shutdown();
}

// A stored file deleted between runs leaves its slot failed, with a message, and no crash.
#[test]
fn deleted_stored_file_fails_its_slot() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);

    let first = started(&folders);
    let imported = first
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");
    let id = first_model_id(&serde_json::to_value(imported).expect("JSON"));
    wait_for(&first, |state| state["face"]["state"] == "running");
    first.shutdown();

    fs::remove_file(folders.models().join(format!("{id}.onnx"))).expect("delete the file");

    let second = started(&folders);
    let state = wait_for(&second, |state| state["face"]["state"] == "failed");

    assert_eq!(state["face"]["modelId"], id.as_str());
    assert!(
        state["face"]["error"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );

    second.shutdown();
}

// The JSON has the names the frontend contract uses, and no others.
#[test]
fn state_json_has_the_contract_names() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);

    service
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");
    let state = wait_for(&service, |state| state["face"]["state"] == "running");

    assert_eq!(
        keys(&state),
        names(&[
            "usable",
            "paused",
            "models",
            "eye",
            "face",
            "axes",
            "calibrationSwap",
            "output",
            "outputStatus",
            "eyelidReset",
            "gazeReset",
            "cheekModelId",
            "cheekError",
        ])
    );
    assert_eq!(
        keys(&state["calibrationSwap"]),
        names(&["count", "slot", "restored"])
    );
    assert_eq!(
        keys(&state["output"]),
        names(&["enabled", "host", "port", "prefix"])
    );
    assert_eq!(
        keys(&state["outputStatus"]),
        names(&["sending", "rateHz", "error"])
    );
    assert_eq!(
        keys(&state["eye"]),
        names(&[
            "modelId",
            "processor",
            "cpuThreads",
            "state",
            "error",
            "provider",
            "gpuError",
        ])
    );
    assert_eq!(
        keys(&state["models"][0]),
        names(&[
            "id",
            "kind",
            "name",
            "fileName",
            "sizeBytes",
            "importedAt",
            "version",
        ])
    );
    assert_eq!(
        keys(&state["axes"][0]),
        names(&["item", "side", "axis", "availability"])
    );

    assert_eq!(state["models"][0]["kind"], "babbleFace");
    assert_eq!(state["face"]["processor"], "auto");
    assert_eq!(state["face"]["cpuThreads"], 1);

    service.shutdown();
}

// Choosing a cheek puff model reloads the face slot with it. Its file missing at the next
// start is reported beside a face slot that runs, and removing the model clears both.
#[test]
fn cheek_model_is_chosen_reported_and_removed() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let first = started(&folders);

    for file in ["face.onnx", "face_240.onnx"] {
        first
            .import(&fixture(file), ModelKind::BabbleFace, &calibration)
            .expect("import");
    }
    let state = wait_for(&first, |state| state["face"]["state"] == "running");
    let cheek = id_of_file(&state, "face_240.onnx");
    assert!(state["cheekModelId"].is_null());

    first.select_cheek(Some(&cheek)).expect("select");
    let state = wait_for(&first, |state| state["face"]["state"] == "running");
    assert_eq!(state["cheekModelId"], cheek.as_str());
    assert!(state["cheekError"].is_null());
    first.shutdown();

    fs::remove_file(folders.models().join(format!("{cheek}.onnx"))).expect("delete the file");

    let second = started(&folders);
    let state = wait_for(&second, |state| state["face"]["state"] == "running");
    assert!(
        state["cheekError"]
            .as_str()
            .is_some_and(|message| message.contains("face_240"))
    );

    second.remove(&cheek).expect("remove");
    let state = wait_for(&second, |state| state["face"]["state"] == "running");
    assert!(state["cheekModelId"].is_null());
    assert!(state["cheekError"].is_null());

    second.shutdown();
}

// Selecting a model for the wrong slot is refused, and the slot keeps what it had.
#[test]
fn selecting_the_wrong_slot_is_refused() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);

    let imported = service
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");
    let id = first_model_id(&serde_json::to_value(imported).expect("JSON"));

    let error = service
        .select(TrackingSlot::Eye, Some(&id), &calibration)
        .expect_err("a face model can't run in the eye slot");

    assert!(error.contains("can't run in that slot"), "{error}");

    service.shutdown();
}

/// The id of the model stored from a file of this name.
fn id_of_file(state: &Value, file_name: &str) -> String {
    state["models"]
        .as_array()
        .and_then(|models| models.iter().find(|model| model["fileName"] == file_name))
        .and_then(|model| model["id"].as_str())
        .expect("a model with that file name")
        .to_owned()
}

/// The left eye's lid range, as the calibration service has it now.
fn lid_range(calibration: &CalibrationService) -> [f32; 2] {
    calibration.calibration().items["eyelid"].sides["left"].axes["openness"].range
}

/// Sets the left eye's lid range, saved.
fn set_lid_range(calibration: &CalibrationService, range: [f32; 2]) {
    let params = AxisParams {
        range,
        ..AxisParams::default_for(Domain::Unit)
    };

    calibration
        .edit(
            CalibrationEdit::Axis {
                item: "eyelid".to_owned(),
                side: "left".to_owned(),
                axis: "openness".to_owned(),
                params,
            },
            true,
        )
        .expect("the lid range is edited");
}

/// The lid range the default calibration gives.
const DEFAULT_LID: [f32; 2] = [0.0, 1.0];

// The eye slot's calibration follows its model's type: a switch to NEXT starts from
// defaults, and LEAP's and NEXT's own edits come back when each is selected again.
#[test]
fn calibration_follows_the_model_type() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);

    let leap = service
        .import(&fixture("leap.onnx"), ModelKind::EtvrLeap, &calibration)
        .expect("import LEAP");
    let leap_id = id_of_file(&json!(leap), "leap.onnx");
    set_lid_range(&calibration, [0.1, 0.3]);

    // NEXT is imported but the eye slot holds LEAP, so it is selected by hand.
    let imported = service
        .import(&fixture("next.onnx"), ModelKind::EtvrNext, &calibration)
        .expect("import NEXT");
    let next_id = id_of_file(&json!(imported), "next.onnx");

    let state = json!(
        service
            .select(TrackingSlot::Eye, Some(&next_id), &calibration)
            .expect("select NEXT")
    );
    assert_eq!(lid_range(&calibration), DEFAULT_LID);
    assert_eq!(
        state["calibrationSwap"],
        json!({"count": 1, "slot": "eye", "restored": false})
    );

    set_lid_range(&calibration, [0.2, 0.6]);

    let state = json!(
        service
            .select(TrackingSlot::Eye, Some(&leap_id), &calibration)
            .expect("select LEAP")
    );
    assert_eq!(lid_range(&calibration), [0.1, 0.3]);
    assert_eq!(
        state["calibrationSwap"],
        json!({"count": 2, "slot": "eye", "restored": true})
    );

    let state = json!(
        service
            .select(TrackingSlot::Eye, Some(&next_id), &calibration)
            .expect("select NEXT again")
    );
    assert_eq!(lid_range(&calibration), [0.2, 0.6]);
    assert_eq!(
        state["calibrationSwap"],
        json!({"count": 3, "slot": "eye", "restored": true})
    );

    service.shutdown();
}

// A restart on the same folders keeps the saved calibration of the type not in use.
#[test]
fn switched_calibration_survives_a_restart() {
    let folders = Folders::new();

    let first = started(&folders);
    let calibration = calibration_at(&folders);
    let leap = first
        .import(&fixture("leap.onnx"), ModelKind::EtvrLeap, &calibration)
        .expect("import LEAP");
    let leap_id = id_of_file(&json!(leap), "leap.onnx");
    set_lid_range(&calibration, [0.1, 0.3]);

    let imported = first
        .import(&fixture("next.onnx"), ModelKind::EtvrNext, &calibration)
        .expect("import NEXT");
    let next_id = id_of_file(&json!(imported), "next.onnx");
    first
        .select(TrackingSlot::Eye, Some(&next_id), &calibration)
        .expect("select NEXT");
    first.shutdown();

    let second = started(&folders);
    let calibration = calibration_at(&folders);
    let state = json!(
        second
            .select(TrackingSlot::Eye, Some(&leap_id), &calibration)
            .expect("select LEAP after the restart")
    );

    assert_eq!(lid_range(&calibration), [0.1, 0.3]);
    assert_eq!(
        state["calibrationSwap"],
        json!({"count": 1, "slot": "eye", "restored": true})
    );

    second.shutdown();
}

// Selecting another model of the type the calibration already belongs to changes nothing.
#[test]
fn another_model_of_the_same_type_does_not_switch() {
    let folders = Folders::new();
    let service = started(&folders);
    let calibration = calibration_at(&folders);

    service
        .import(&fixture("leap.onnx"), ModelKind::EtvrLeap, &calibration)
        .expect("import LEAP");
    set_lid_range(&calibration, [0.1, 0.3]);

    let second = service
        .import(&fixture("leap.onnx"), ModelKind::EtvrLeap, &calibration)
        .expect("import the same type again");
    let second_id = id_of_file(&json!(second), "leap.onnx");
    let state = json!(
        service
            .select(TrackingSlot::Eye, Some(&second_id), &calibration)
            .expect("select the second LEAP")
    );

    assert_eq!(lid_range(&calibration), [0.1, 0.3]);
    assert_eq!(state["calibrationSwap"]["count"], 0);

    service.shutdown();
}

// Removing the selected model leaves the calibration alone, so importing a model of
// the same type later doesn't switch either.
#[test]
fn removing_then_importing_the_same_type_does_not_switch() {
    let folders = Folders::new();
    let service = started(&folders);
    let calibration = calibration_at(&folders);

    let leap = service
        .import(&fixture("leap.onnx"), ModelKind::EtvrLeap, &calibration)
        .expect("import LEAP");
    let leap_id = id_of_file(&json!(leap), "leap.onnx");
    set_lid_range(&calibration, [0.1, 0.3]);

    service.remove(&leap_id).expect("remove LEAP");
    let again = service
        .import(&fixture("leap.onnx"), ModelKind::EtvrLeap, &calibration)
        .expect("import LEAP again");
    let state = json!(again);
    let new_id = id_of_file(&state, "leap.onnx");

    assert_eq!(state["eye"]["modelId"], new_id.as_str());
    assert_eq!(lid_range(&calibration), [0.1, 0.3]);
    assert_eq!(state["calibrationSwap"]["count"], 0);

    service.shutdown();
}

/// Reads one OSC message holding one float: its address and its value.
fn osc_message(datagram: &[u8]) -> (String, f32) {
    let end = datagram
        .iter()
        .position(|&byte| byte == 0)
        .expect("a NUL after the address");
    let address = String::from_utf8(datagram[..end].to_vec()).expect("an address");

    let tag = (end + 4) & !3;
    assert_eq!(&datagram[tag..tag + 4], b",f\0\0", "the type tag");

    let bytes: [u8; 4] = datagram[tag + 4..tag + 8].try_into().expect("four bytes");

    (address, f32::from_be_bytes(bytes))
}

// Property: values from the real engine go out over UDP at their registry addresses, as finite numbers in -1..=1.
#[test]
fn engine_values_reach_the_output_socket() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);

    let socket = UdpSocket::bind("127.0.0.1:0").expect("bind the receiver");
    socket.set_nonblocking(true).expect("non-blocking");
    let port = socket.local_addr().expect("address").port();

    service
        .set_output(OutputSettings {
            enabled: true,
            host: "127.0.0.1".to_owned(),
            port,
            prefix: String::new(),
        })
        .expect("output on");
    calibration.set_output_sink(service.output_sink());

    // The synthetic source runs here, so the engine has values without a model.
    let mut runtime = calibration.runtime(0x5EED);
    let wanted = ["/LeftEyeX", "/LeftEyeY", "/RightEyeX", "/RightEyeY"];
    let mut received: HashMap<String, Vec<f32>> = HashMap::new();

    let started_at = Instant::now();
    let mut t = 0.0;
    while started_at.elapsed() < Duration::from_secs(5)
        && !wanted.iter().all(|address| received.contains_key(*address))
    {
        runtime.sample(t);
        runtime.tick(t);
        t += 1.0 / 60.0;

        let mut buffer = [0; 512];
        while let Ok(len) = socket.recv(&mut buffer) {
            let (address, value) = osc_message(&buffer[..len]);
            received.entry(address).or_default().push(value);
        }

        std::thread::sleep(Duration::from_millis(8));
    }

    for address in wanted {
        let samples = received.get(address).cloned().unwrap_or_default();

        assert!(!samples.is_empty(), "{address} never arrived");
        for value in samples {
            assert!(
                value.is_finite() && (-1.0..=1.0).contains(&value),
                "{address} sent {value}"
            );
        }
    }

    service.shutdown();
}

// Property: output settings that fail the checks are refused with a message, and the stored settings stay as they were.
#[test]
fn bad_output_settings_are_refused_and_change_nothing() {
    let folders = Folders::new();
    let service = started(&folders);
    let before = json(&service)["output"].clone();

    let error = service
        .set_output(OutputSettings {
            enabled: true,
            prefix: "tracking".to_owned(),
            ..OutputSettings::default()
        })
        .expect_err("a prefix without a slash");

    assert!(error.contains("start with '/'"), "{error}");
    assert_eq!(json(&service)["output"], before);

    service.shutdown();
}

// Property: output settings are saved, and a new service on the same folder starts with them.
#[test]
fn output_settings_survive_a_restart() {
    let folders = Folders::new();
    let service = started(&folders);
    let settings = OutputSettings {
        enabled: true,
        host: "127.0.0.1".to_owned(),
        port: 9123,
        prefix: "/tracking".to_owned(),
    };

    service
        .set_output(settings.clone())
        .expect("output settings");
    service.shutdown();

    let again = started(&folders);

    assert_eq!(again.state().output, settings);
    again.shutdown();
}

// Landmarks go out only when they change: a new set, or none once they are gone.
// Cameras without points never send anything.
#[test]
fn landmarks_are_sent_when_they_change() {
    let arrived = Instant::now();
    let set = |seq: u64| Landmarks {
        seq,
        arrived,
        points: [[0.5, 0.25]; 7],
        refused: seq == 3,
    };
    let mut last = [None; 3];

    let first = landmark_changes(&mut last, [Some(set(1)), None, None]);
    assert_eq!(
        first,
        [LandmarksView {
            camera: 0,
            points: Some(vec![[0.5, 0.25]; 7]),
            refused: false,
        }]
    );

    // The same set again sends nothing.
    assert!(landmark_changes(&mut last, [Some(set(1)), None, None]).is_empty());

    let both = landmark_changes(&mut last, [Some(set(2)), Some(set(3)), None]);
    let cameras: Vec<u8> = both.iter().map(|change| change.camera).collect();
    assert_eq!(cameras, [0, 1]);
    assert!(both[1].refused && !both[0].refused);

    let gone = landmark_changes(&mut last, [None, Some(set(3)), None]);
    assert_eq!(
        gone,
        [LandmarksView {
            camera: 0,
            points: None,
            refused: false,
        }]
    );
}

// Recordings go to the state folder's `recordings`, under a name the page can't use to
// leave it, and never over an earlier one.
#[test]
fn recordings_get_safe_new_names() {
    let folders = Folders::new();
    let service = TrackingService::new(&default_crops(), &folders.state());

    let record = |name: &str| {
        let state = service
            .start_recording(name, vec![0, 1], 5, json!({ "0": { "FLIP_X": 1 } }))
            .expect("recording starts");

        service.stop_recording();
        state.recording.expect("a recording").path
    };

    let first = record("../../escape me");
    let second = record("../../escape me");

    let folder = folders.state().join("recordings");
    assert_eq!(first, folder.join("escapeme.ltrec"));
    assert_eq!(second, folder.join("escapeme-2.ltrec"));
    assert!(first.exists() && second.exists());

    let state = service.recording_state();
    assert!(state.recording.expect("the last one").done);
    assert_eq!(state.folder, folder);
}

// A recording needs a camera, and a service without a state folder has nowhere to put it.
#[test]
fn recordings_need_a_camera_and_a_folder() {
    let folders = Folders::new();
    let service = TrackingService::new(&default_crops(), &folders.state());

    assert!(
        service
            .start_recording("x", vec![], 5, Value::Null)
            .is_err()
    );
    assert!(
        service
            .start_recording("x", vec![3], 5, Value::Null)
            .is_err()
    );
    assert!(service.recording_state().recording.is_none());

    let homeless = TrackingService::new(&default_crops(), Path::new(""));
    assert!(
        homeless
            .start_recording("x", vec![0], 5, Value::Null)
            .is_err()
    );
}

/// The type tags of the next request to the Babble module, or `None` when none comes in
/// time. The request repeats every second.
fn next_module_request(socket: &UdpSocket) -> Option<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut buffer = [0; 512];

    while Instant::now() < deadline {
        let Ok(len) = socket.recv(&mut buffer) else {
            continue;
        };

        if let Some(tags) = buffer[..len].strip_prefix(b"/vrcft/initialize\0\0\0") {
            return Some(tags.to_vec());
        }
    }

    None
}

// Property: the Babble module is asked only for what a model is chosen for, paused or not, also after a restart, and no
// longer once the model is gone.
#[test]
fn the_module_is_asked_for_what_has_a_model() {
    let folders = Folders::new();
    let calibration = calibration_at(&folders);
    let service = started(&folders);

    let socket = UdpSocket::bind("127.0.0.1:0").expect("bind the receiver");
    socket
        .set_read_timeout(Some(Duration::from_millis(50)))
        .expect("a read timeout");
    let port = socket.local_addr().expect("address").port();

    service
        .set_output(OutputSettings {
            enabled: true,
            port,
            ..OutputSettings::default()
        })
        .expect("output on");
    assert_eq!(next_module_request(&socket), None);

    let imported = service
        .import(&fixture("face.onnx"), ModelKind::BabbleFace, &calibration)
        .expect("import");
    let id = first_model_id(&serde_json::to_value(imported).expect("JSON"));
    service.set_paused(true);
    assert_eq!(next_module_request(&socket).as_deref(), Some(&b",FT\0"[..]));
    service.shutdown();

    let service = started(&folders);
    assert_eq!(next_module_request(&socket).as_deref(), Some(&b",FT\0"[..]));

    service.remove(&id).expect("remove");

    // One that was already on its way may still arrive.
    std::thread::sleep(Duration::from_millis(100));
    let mut buffer = [0; 512];
    while socket.recv(&mut buffer).is_ok() {}
    assert_eq!(next_module_request(&socket), None);

    service.shutdown();
}
