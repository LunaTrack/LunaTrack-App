//! Calibration service: files, edits, jobs with injected time, snapshots.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use calib::{
    AxisParams, DivergenceClamp, DotWindow, EyeSettings, EyeSide, GazeMode, GazeRun, Global,
    ItemCalib, Job, JobKind, MapMode, MaxDivergence, RunContext,
};
use lunatrack_lib::calibration::{
    CalibrationEdit, CalibrationService, GAZE_RUNS_DIR, InputSource, LiveSnapshot, PreviewFrame,
    Runtime,
};
use tauri::ipc::{Channel, InvokeResponseBody};

/// Removes the temp directory when the test ends, also on a panic.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "lunatrack_calibration_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A service that keeps everything in memory.
fn in_memory() -> CalibrationService {
    CalibrationService::new(Path::new(""))
}

/// An edit that moves the left gaze x center.
fn center_edit(center: f32) -> CalibrationEdit {
    CalibrationEdit::Axis {
        item: "gaze".to_owned(),
        side: "left".to_owned(),
        axis: "x".to_owned(),
        params: AxisParams {
            center,
            ..AxisParams::default()
        },
    }
}

/// A global edit with the shortest recenter countdown, so tests stay short.
fn short_recenter() -> CalibrationEdit {
    CalibrationEdit::Global {
        global: Global {
            recenter_delay_sec: 1.0,
            ..Global::default()
        },
    }
}

/// The left gaze x center of the service's calibration.
fn center_of(service: &CalibrationService) -> f32 {
    service.calibration().items["gaze"].sides["left"].axes["x"].center
}

/// Drives a runtime for `seconds` of injected time at 60 Hz; returns the end time.
fn drive(runtime: &mut Runtime, from: f64, seconds: f64) -> f64 {
    let mut t = from;

    while t < from + seconds {
        runtime.sample(t);
        runtime.tick(t);
        t += 1.0 / 60.0;
    }

    t
}

#[test]
fn edits_survive_a_restart() {
    // Property: every edit is saved, so a new service on the same directory
    // sees it, and no temporary file remains.
    let dir = TempDir::new("round_trip");
    let service = CalibrationService::new(&dir.0);

    service.edit(center_edit(0.25), true).expect("edits");

    let again = CalibrationService::new(&dir.0);

    assert_eq!(center_of(&again), 0.25);
    assert!(!dir.0.join("calibration.json.tmp").exists());
}

#[test]
fn corrupt_file_is_set_aside_and_defaults_are_used() {
    // Property: an unparsable calibration never blocks startup; the bad file
    // is kept as .corrupt (replacing an older one) for inspection.
    let dir = TempDir::new("corrupt");
    std::fs::write(dir.0.join("calibration.json.corrupt"), "old").expect("writes");
    std::fs::write(dir.0.join("calibration.json"), "{ not json").expect("writes");

    let service = CalibrationService::new(&dir.0);

    assert_eq!(center_of(&service), 0.0);
    assert!(!dir.0.join("calibration.json").exists());
    assert_eq!(
        std::fs::read_to_string(dir.0.join("calibration.json.corrupt")).expect("reads"),
        "{ not json"
    );
}

#[test]
fn invalid_layout_override_falls_back_with_a_warning() {
    // Property: a broken layout file is replaced by the embedded layout and
    // the warning names the file and the reason.
    let dir = TempDir::new("bad_layout");
    std::fs::write(
        dir.0.join("calibration_layout.json"),
        r#"{ "version": 99, "groups": [] }"#,
    )
    .expect("writes");

    let info = CalibrationService::new(&dir.0).layout_info();
    let warning = info.warning.expect("warns");

    assert!(warning.contains("calibration_layout.json"), "{warning}");
    assert!(warning.contains("version"), "{warning}");
    assert!(info.layout.item("gaze").is_some());
}

#[test]
fn valid_layout_override_is_used() {
    // Property: a valid override replaces the embedded layout without warning,
    // and a missing file also gives no warning.
    let dir = TempDir::new("good_layout");
    assert!(
        CalibrationService::new(&dir.0)
            .layout_info()
            .warning
            .is_none()
    );

    std::fs::write(
        dir.0.join("calibration_layout.json"),
        r#"{ "version": 1, "groups": [ { "id": "g", "label": "G", "items": [
            { "id": "only", "label": "Only",
              "sides": [ { "id": "c", "label": "C" } ],
              "axes": [ { "id": "a", "label": "A", "domain": "unit" } ] } ] } ] }"#,
    )
    .expect("writes");

    let info = CalibrationService::new(&dir.0).layout_info();

    // The override is used, and it says that tracking can't drive what it left out.
    let warning = info.warning.expect("warns about the missing axes");
    assert!(warning.contains("calibration_layout.json"), "{warning}");
    assert!(warning.contains("gaze/left/x"), "{warning}");
    assert!(info.layout.item("only").is_some());
    assert!(info.layout.item("gaze").is_none());
}

#[test]
fn every_layout_action_can_run() {
    // Property: no action of the default layout is unavailable, the eyelid item
    // offers its own job, and starting a job the item does not offer is rejected.
    let service = in_memory();

    assert!(service.layout_info().unavailable_actions.is_empty());
    assert!(service.start_job("eyelid", JobKind::LookAround).is_err());
    service
        .start_job("eyelid", JobKind::Eyelid)
        .expect("the eyelid job starts");
}

#[test]
fn edits_are_normalised_and_unknown_names_rejected() {
    // Property: a reversed range is repaired before storing, and an edit that
    // names something outside the layout fails without changing anything.
    let service = in_memory();

    let calibration = service
        .edit(
            CalibrationEdit::Axis {
                item: "gaze".to_owned(),
                side: "left".to_owned(),
                axis: "x".to_owned(),
                params: AxisParams {
                    range: [0.8, -0.8],
                    ..AxisParams::default()
                },
            },
            true,
        )
        .expect("edits");

    assert_eq!(
        calibration.items["gaze"].sides["left"].axes["x"].range,
        [-0.8, 0.8]
    );

    let before = service.calibration();
    let bad_edits = [
        CalibrationEdit::ResetItem {
            item: "nope".to_owned(),
        },
        CalibrationEdit::ResetSide {
            item: "gaze".to_owned(),
            side: "middle".to_owned(),
        },
        CalibrationEdit::Mode {
            item: "gaze".to_owned(),
            side: "nope".to_owned(),
            mode: MapMode::Graph,
        },
        CalibrationEdit::Axis {
            item: "gaze".to_owned(),
            side: "left".to_owned(),
            axis: "nope".to_owned(),
            params: AxisParams::default(),
        },
    ];

    for bad in bad_edits {
        assert!(service.edit(bad, true).is_err());
    }
    assert_eq!(service.calibration(), before);
}

#[test]
fn global_edit_clamps_the_engine_rate() {
    // Property: the engine rate is forced into its allowed range.
    let service = in_memory();
    let global = Global {
        engine_rate_hz: 10_000.0,
        ..Global::default()
    };

    let calibration = service
        .edit(CalibrationEdit::Global { global }, true)
        .expect("edits");

    assert_eq!(calibration.global.engine_rate_hz, 240.0);
}

#[test]
fn reset_item_restores_defaults() {
    // Property: resetting an item discards its edits but leaves the others.
    let service = in_memory();

    service.edit(center_edit(0.3), true).expect("edits");
    service
        .edit(
            CalibrationEdit::LrSync {
                item: "eyelid".to_owned(),
                value: 0.7,
            },
            true,
        )
        .expect("edits");
    service
        .edit(
            CalibrationEdit::ResetItem {
                item: "gaze".to_owned(),
            },
            true,
        )
        .expect("resets");

    assert_eq!(center_of(&service), 0.0);
    assert_eq!(service.calibration().items["eyelid"].lr_sync, 0.7);
}

#[test]
fn job_applies_a_result_and_undo_restores_it() {
    // Property: a finished recenter changes the center and saves it, undo puts
    // the old calibration back once, and an edit of the item drops its undo.
    let dir = TempDir::new("job");
    let service = CalibrationService::new(&dir.0);
    let mut runtime = service.runtime(7);

    service.edit(short_recenter(), true).expect("edits");
    service
        .start_job_at("gaze", JobKind::Recenter, 0.0)
        .expect("starts");
    assert!(
        service.start_job("gaze", JobKind::Recenter).is_err(),
        "only one job at a time"
    );

    drive(&mut runtime, 0.0, 1.5);

    let moved = center_of(&service);
    assert_ne!(moved, 0.0);
    assert_eq!(center_of(&CalibrationService::new(&dir.0)), moved);

    service.undo_job("gaze").expect("undoes");
    assert_eq!(center_of(&service), 0.0);
    assert!(service.undo_job("gaze").is_err(), "snapshot is single use");

    service
        .start_job_at("gaze", JobKind::Recenter, 2.0)
        .expect("starts again");
    drive(&mut runtime, 2.0, 1.5);
    service.edit(center_edit(0.1), true).expect("edits");
    assert!(service.undo_job("gaze").is_err());
}

#[test]
fn watcher_gets_snapshots_with_the_job_result() {
    // Property: the watched item's snapshots list sides and axes in layout
    // order, show the running job, and carry the outcome after it ends.
    let service = in_memory();
    let mut runtime = service.runtime(7);
    let received = Arc::new(Mutex::new(Vec::<LiveSnapshot>::new()));

    let sink = Arc::clone(&received);
    service
        .watch(
            "gaze",
            Channel::new(move |body| {
                if let InvokeResponseBody::Json(text) = body {
                    sink.lock()
                        .expect("lock")
                        .push(serde_json::from_str(&text).expect("snapshot json"));
                }

                Ok(())
            }),
        )
        .expect("watches");
    assert!(
        service.watch("nope", Channel::new(|_| Ok(()))).is_err(),
        "unknown item"
    );

    service.edit(short_recenter(), true).expect("edits");
    service
        .start_job_at("gaze", JobKind::Recenter, 0.0)
        .expect("starts");
    drive(&mut runtime, 0.0, 1.5);

    let snapshots = received.lock().expect("lock");
    let first = &snapshots[0];
    let sides: Vec<_> = first.sides.iter().map(|s| s.side.as_str()).collect();
    let axes: Vec<_> = first.sides[0]
        .axes
        .iter()
        .map(|a| a.axis.as_str())
        .collect();

    assert_eq!(first.item, "gaze");
    assert_eq!(sides, ["left", "right"]);
    assert_eq!(axes, ["x", "y"]);
    assert!(snapshots.iter().any(|s| s.job.is_some()));
    assert!(
        snapshots
            .iter()
            .any(|s| s.job_result.as_ref().is_some_and(|r| r.ok))
    );
}

/// Subscribes to the preview and collects its frames.
fn watch_preview(service: &CalibrationService) -> (Vec<String>, Arc<Mutex<Vec<PreviewFrame>>>) {
    let received = Arc::new(Mutex::new(Vec::<PreviewFrame>::new()));
    let sink = Arc::clone(&received);

    let names = service.subscribe_preview(Channel::new(move |body| {
        if let InvokeResponseBody::Json(text) = body {
            sink.lock()
                .expect("lock")
                .push(serde_json::from_str(&text).expect("frame json"));
        }

        Ok(())
    }));

    (names, received)
}

#[test]
fn the_preview_runs_beside_the_item_watcher() {
    // Property: the preview has its own subscription, gets one value per name, is
    // held to 30 frames a second under a faster engine, and stops when told to.
    let service = in_memory();
    let mut runtime = service.runtime(7);
    let snapshots = watch_gaze(&service);
    let (names, frames) = watch_preview(&service);

    let t = drive(&mut runtime, 0.0, 1.0);
    let count = frames.lock().expect("lock").len();

    assert!(!snapshots.lock().expect("lock").is_empty());
    assert!((28..=31).contains(&count), "{count} frames in a second");

    let last = frames
        .lock()
        .expect("lock")
        .last()
        .cloned()
        .expect("a frame");
    assert_eq!(last.values.len(), names.len());
    assert!(last.values.iter().all(Option::is_some));
    assert!(names.iter().any(|name| name == "jawOpen"));

    service.unsubscribe_preview();
    drive(&mut runtime, t, 0.5);

    assert_eq!(frames.lock().expect("lock").len(), count);
}

#[test]
fn the_preview_shows_nothing_for_idle_axes() {
    // Property: an axis with no data has no value, never a stale or made-up one.
    let service = in_memory();
    let mut runtime = service.runtime_with_tracking(7, Box::new(calib::IdleSource::default()));
    let (_, frames) = watch_preview(&service);

    drive(&mut runtime, 0.0, 0.2);

    let frames = frames.lock().expect("lock");
    let last = frames.last().expect("a frame");

    assert!(last.values.iter().all(Option::is_none));
}

#[test]
fn memory_only_service_never_writes_files() {
    // Property: with no state directory edits and jobs stay in memory and the
    // working directory gains no calibration file.
    let service = in_memory();

    service.edit(center_edit(0.2), true).expect("edits");

    assert_eq!(center_of(&service), 0.2);
    assert!(!Path::new("calibration.json").exists());
    assert!(!Path::new("calibration.json.tmp").exists());
}

#[test]
fn sim_rate_is_clamped_and_rejects_nan() {
    // Property: the simulated rate stays within 5..120 Hz and shows up in the stats.
    let service = in_memory();

    service.set_sim_rate(1000.0).expect("sets");

    assert_eq!(service.stats().sim_rate_hz, 120.0);
    assert!(service.set_sim_rate(f32::NAN).is_err());
}

#[test]
fn unpersisted_edits_apply_but_are_not_saved() {
    // Property: an edit sent with persist=false changes the live calibration
    // but not the file; the next persisted edit writes everything.
    let dir = TempDir::new("unpersisted");

    let service = CalibrationService::new(&dir.0);
    service.edit(center_edit(0.2), false).expect("edits");
    assert_eq!(center_of(&service), 0.2);
    assert_eq!(center_of(&CalibrationService::new(&dir.0)), 0.0);

    service.edit(center_edit(0.3), true).expect("edits");
    assert_eq!(center_of(&CalibrationService::new(&dir.0)), 0.3);
}

#[test]
fn reset_axis_touches_only_that_axis() {
    // Property: resetting one axis restores its defaults and leaves the
    // other axes of the item alone.
    let service = in_memory();
    service.edit(center_edit(0.25), true).expect("edits");
    service
        .edit(
            CalibrationEdit::Axis {
                item: "gaze".to_owned(),
                side: "left".to_owned(),
                axis: "y".to_owned(),
                params: AxisParams {
                    center: 0.1,
                    ..AxisParams::default()
                },
            },
            true,
        )
        .expect("edits");

    service
        .edit(
            CalibrationEdit::ResetAxis {
                item: "gaze".to_owned(),
                side: "left".to_owned(),
                axis: "x".to_owned(),
            },
            true,
        )
        .expect("resets");

    let left = &service.calibration().items["gaze"].sides["left"];
    assert_eq!(left.axes["x"].center, 0.0);
    assert_eq!(left.axes["y"].center, 0.1);

    // Unknown axes are rejected like any other edit.
    let bad = CalibrationEdit::ResetAxis {
        item: "gaze".to_owned(),
        side: "left".to_owned(),
        axis: "w".to_owned(),
    };
    assert!(service.edit(bad, true).is_err());
}

#[test]
fn reset_center_zeroes_every_center_of_the_item() {
    // Property: resetting the center sets it to 0 on every side and axis of
    // the item and keeps the other parameters.
    let service = in_memory();
    let mut params = AxisParams {
        center: 0.3,
        ..AxisParams::default()
    };
    params.range = [-0.5, 0.5];
    for side in ["left", "right"] {
        service
            .edit(
                CalibrationEdit::Axis {
                    item: "gaze".to_owned(),
                    side: side.to_owned(),
                    axis: "y".to_owned(),
                    params: params.clone(),
                },
                true,
            )
            .expect("edits");
    }

    service
        .edit(
            CalibrationEdit::ResetCenter {
                item: "gaze".to_owned(),
            },
            true,
        )
        .expect("resets");

    let item = &service.calibration().items["gaze"];
    for side in ["left", "right"] {
        assert_eq!(item.sides[side].axes["y"].center, 0.0);
        assert_eq!(item.sides[side].axes["y"].range, [-0.5, 0.5]);
    }
}

/// Collects the snapshots of `item`.
fn watch_gaze(service: &CalibrationService) -> Arc<Mutex<Vec<LiveSnapshot>>> {
    let received = Arc::new(Mutex::new(Vec::<LiveSnapshot>::new()));
    let sink = Arc::clone(&received);

    service
        .watch(
            "gaze",
            Channel::new(move |body| {
                if let InvokeResponseBody::Json(text) = body {
                    sink.lock()
                        .expect("lock")
                        .push(serde_json::from_str(&text).expect("snapshot json"));
                }

                Ok(())
            }),
        )
        .expect("watches");

    received
}

#[test]
fn tracking_is_the_default_source_and_shows_no_data_when_idle() {
    // Property: with nothing feeding tracking, every axis says so, and generated
    // motion never appears unless asked for.
    let service = in_memory();
    let mut runtime = service.runtime_with_tracking(7, Box::new(calib::IdleSource::default()));
    let received = watch_gaze(&service);

    assert_eq!(service.stats().input_source, InputSource::Tracking);

    drive(&mut runtime, 0.0, 0.1);

    let snapshots = received.lock().expect("lock");
    let last = snapshots.last().expect("a snapshot");

    assert_eq!(last.input_source, InputSource::Tracking);
    assert!(
        last.sides
            .iter()
            .flat_map(|s| &s.axes)
            .all(|a| !a.output.active)
    );
}

#[test]
fn the_developer_switch_changes_the_source_both_ways() {
    // Property: the switch reaches the snapshots, all axes come alive on generated
    // motion, and going back drops its values instead of showing them as tracked.
    let service = in_memory();
    let mut runtime = service.runtime_with_tracking(7, Box::new(calib::IdleSource::default()));
    let received = watch_gaze(&service);

    service.set_input_source(InputSource::Simulated);
    let t = drive(&mut runtime, 0.0, 0.5);

    {
        let snapshots = received.lock().expect("lock");
        let last = snapshots.last().expect("a snapshot");

        assert_eq!(last.input_source, InputSource::Simulated);
        assert!(
            last.sides
                .iter()
                .flat_map(|s| &s.axes)
                .all(|a| a.output.active)
        );
        assert!(last.sides[0].axes[0].output.raw != 0.0);
    }

    service.set_input_source(InputSource::Tracking);
    drive(&mut runtime, t, 0.1);

    let snapshots = received.lock().expect("lock");
    let last = snapshots.last().expect("a snapshot");

    assert_eq!(last.input_source, InputSource::Tracking);
    assert!(
        last.sides
            .iter()
            .flat_map(|s| &s.axes)
            .all(|a| !a.output.active)
    );
    assert_eq!(last.sides[0].axes[0].output.raw, 0.0);
}

#[test]
fn a_job_with_idle_tracking_fails_with_a_reason() {
    // Property: calibrating on no data is reported and changes nothing, and it
    // doesn't leave the job running.
    let service = in_memory();
    let mut runtime = service.runtime_with_tracking(7, Box::new(calib::IdleSource::default()));
    let received = watch_gaze(&service);

    service.edit(short_recenter(), true).expect("edits");
    service
        .start_job_at("gaze", JobKind::Recenter, 0.0)
        .expect("starts");
    drive(&mut runtime, 0.0, 1.5);

    assert_eq!(center_of(&service), 0.0);

    let snapshots = received.lock().expect("lock");
    assert!(snapshots.iter().any(|s| {
        s.job_result
            .as_ref()
            .is_some_and(|r| !r.ok && r.message.is_some())
    }));
}

/// A calibration of the eyelid item with a recognisable lid range.
fn lid_calib(range: [f32; 2]) -> ItemCalib {
    let mut eyelid = ItemCalib::default();
    let params = AxisParams {
        range,
        ..AxisParams::default_for(calib::Domain::Unit)
    };

    eyelid
        .sides
        .entry("left".to_owned())
        .or_default()
        .axes
        .insert("openness".to_owned(), params);

    eyelid
}

#[test]
fn swap_items_returns_the_old_values_and_applies_the_new() {
    // Property: the swap returns what the items had, applies the replacement, and
    // sends an item missing from the replacement back to its defaults.
    let service = in_memory();
    service.edit(center_edit(0.25), true).expect("edits");

    let replacement = BTreeMap::from([("eyelid".to_owned(), lid_calib([0.1, 0.3]))]);
    let old = service
        .swap_items(&["gaze", "eyelid"], &replacement)
        .expect("swaps");

    assert_eq!(old["gaze"].sides["left"].axes["x"].center, 0.25);
    assert_eq!(
        service.calibration().items["eyelid"].sides["left"].axes["openness"].range,
        [0.1, 0.3]
    );
    assert_eq!(center_of(&service), 0.0);
}

#[test]
fn swap_items_skips_unknown_items() {
    // Property: an id the layout does not have is skipped without an error.
    let service = in_memory();
    let before = service.calibration();

    let old = service
        .swap_items(&["nope"], &BTreeMap::new())
        .expect("skips it");

    assert!(old.is_empty());
    assert_eq!(service.calibration(), before);
}

#[test]
fn swapped_items_are_saved() {
    // Property: a swap is written to the calibration file, so a restart sees it.
    let dir = TempDir::new("swap_saved");
    let service = CalibrationService::new(&dir.0);
    service.edit(center_edit(0.25), true).expect("edits");

    service
        .swap_items(&["gaze"], &BTreeMap::new())
        .expect("swaps");

    assert_eq!(center_of(&CalibrationService::new(&dir.0)), 0.0);
}

#[test]
fn swap_cancels_only_the_jobs_of_its_items() {
    // Property: a job on a swapped item is canceled, while a job on another item
    // keeps running.
    let service = in_memory();

    service
        .start_job_at("gaze", JobKind::Recenter, 0.0)
        .expect("starts");
    service
        .swap_items(&["eyelid"], &BTreeMap::new())
        .expect("swaps the other item");
    assert!(
        service
            .start_job_at("eyelid", JobKind::Eyelid, 0.0)
            .is_err(),
        "the gaze job still runs"
    );

    service
        .swap_items(&["gaze"], &BTreeMap::new())
        .expect("swaps the job's item");
    service
        .start_job_at("eyelid", JobKind::Eyelid, 0.0)
        .expect("the gaze job was canceled");
}

#[test]
fn swap_drops_the_undo_of_its_items() {
    // Property: after a finished job, a swap of its item leaves nothing to undo.
    let service = in_memory();
    let mut runtime = service.runtime(7);

    service.edit(short_recenter(), true).expect("edits");
    service
        .start_job_at("gaze", JobKind::Recenter, 0.0)
        .expect("starts");
    drive(&mut runtime, 0.0, 1.5);
    assert_ne!(center_of(&service), 0.0);

    service
        .swap_items(&["gaze"], &BTreeMap::new())
        .expect("swaps");

    assert!(service.undo_job("gaze").is_err(), "the snapshot is gone");
}

/// Reports one value on the left gaze x, which a test can change.
struct StepSource(Arc<Mutex<f32>>);

impl calib::RawSource for StepSource {
    fn sample(&mut self, _t: f64) -> calib::RawFrame {
        let mut frame = calib::RawFrame::new();
        frame.set("gaze", "left", "x", *self.0.lock().expect("lock"));

        frame
    }
}

#[test]
fn swapping_an_item_restarts_its_filter() {
    // Property: after a swap the filter takes the new value at once. Without the
    // restart it would blend in the old model's values, which are on another scale.
    let service = in_memory();
    let value = Arc::new(Mutex::new(0.8));
    let mut runtime = service.runtime_with_tracking(7, Box::new(StepSource(Arc::clone(&value))));
    let received = watch_gaze(&service);

    let left_x = |received: &Arc<Mutex<Vec<LiveSnapshot>>>| {
        let snapshots = received.lock().expect("lock");
        let last = snapshots.last().expect("a snapshot");

        last.sides[0].axes[0].output.value
    };

    // A change without a swap is smoothed, so the old value still shows in the result.
    let t = drive(&mut runtime, 0.0, 1.0);
    *value.lock().expect("lock") = 0.0;
    let t = drive(&mut runtime, t, 0.02);
    assert!(left_x(&received) > 0.01, "{}", left_x(&received));

    // The same change with a swap isn't.
    *value.lock().expect("lock") = 0.8;
    let t = drive(&mut runtime, t, 1.0);
    *value.lock().expect("lock") = 0.0;
    service
        .swap_items(&["gaze"], &BTreeMap::new())
        .expect("swaps");
    drive(&mut runtime, t, 0.02);
    assert_eq!(left_x(&received), 0.0);
}

/// A max divergence edit of `item`.
fn max_divergence_edit(item: &str, enabled: bool, value: f32) -> CalibrationEdit {
    CalibrationEdit::MaxDivergence {
        item: item.to_owned(),
        max_divergence: MaxDivergence { enabled, value },
    }
}

#[test]
fn eye_settings_apply_persist_and_normalize() {
    // Property: the eye settings take effect, survive a reload, and come back in range.
    let dir = TempDir::new("eye");
    let service = CalibrationService::new(&dir.0);
    let eye = EyeSettings {
        gaze_mode: GazeMode::Fused,
        dominant_eye: EyeSide::Right,
        divergence_clamp: DivergenceClamp {
            enabled: true,
            max_converge_x: 9.0,
            max_gap_y: 0.2,
        },
        gaze_full_scale_deg: 99.0,
        widen: false,
        widen_dead_zone: 0.95,
    };

    let calibration = service
        .edit(CalibrationEdit::Eye { eye }, true)
        .expect("edits");

    assert_eq!(calibration.eye.gaze_full_scale_deg, 60.0);
    assert!(!calibration.eye.widen);
    assert_eq!(calibration.eye.widen_dead_zone, 0.8);

    assert_eq!(calibration.eye.gaze_mode, GazeMode::Fused);
    assert_eq!(calibration.eye.divergence_clamp.max_converge_x, 2.0);
    assert_eq!(calibration.eye.divergence_clamp.max_gap_y, 0.2);

    let reloaded = CalibrationService::new(&dir.0).calibration();
    assert_eq!(reloaded.eye, calibration.eye);
}

#[test]
fn max_divergence_applies_to_items_with_lr_sync_only() {
    // Property: an item with L/R sync takes the setting and keeps it on disk. Gaze,
    // an item without sync, and an unknown item are refused, and nothing changes.
    let dir = TempDir::new("max_divergence");
    let service = CalibrationService::new(&dir.0);

    service
        .edit(max_divergence_edit("eyelid", true, 0.4), true)
        .expect("edits");

    let expected = MaxDivergence {
        enabled: true,
        value: 0.4,
    };
    assert_eq!(
        service.calibration().items["eyelid"].max_divergence,
        expected
    );
    assert_eq!(
        CalibrationService::new(&dir.0).calibration().items["eyelid"].max_divergence,
        expected
    );

    for item in ["gaze", "jaw_x", "nope"] {
        assert!(
            service
                .edit(max_divergence_edit(item, true, 0.9), true)
                .is_err(),
            "{item} must be refused"
        );
    }

    let gaze = service.calibration().items.get("gaze").cloned();
    assert!(gaze.is_none_or(|item| item.max_divergence == MaxDivergence::default()));
}

#[test]
fn max_divergence_edit_drops_the_undo_of_its_item() {
    // Property: editing max divergence drops the item's undo snapshot, as other edits
    // of the item do. A control run shows the job left a snapshot to drop.
    let control = after_eyelid_job();
    assert!(
        control.undo_job("eyelid").is_ok(),
        "the job left a snapshot"
    );

    let service = after_eyelid_job();
    service
        .edit(max_divergence_edit("eyelid", true, 0.3), true)
        .expect("edits");

    assert!(service.undo_job("eyelid").is_err(), "the snapshot is gone");
}

/// Eyelids that follow the eyelid job's steps as [`run_eyelid_steps`] confirms them:
/// open, closed from 6.5 s, wide from 12.5 s.
/// The synthetic source's lids only wander around 0.7 and never close.
struct EyelidSteps;

impl calib::RawSource for EyelidSteps {
    fn sample(&mut self, t: f64) -> calib::RawFrame {
        let lid = match t {
            t if t < 6.5 => 0.5,
            t if t < 12.5 => 0.1,
            _ => 0.6,
        };
        let mut frame = calib::RawFrame::new();
        for side in ["left", "right"] {
            frame.set("eyelid", side, "openness", lid);
        }

        frame
    }
}

/// Runs an eyelid job that starts at 0 to its end: each of its three steps is confirmed a
/// second after it asks, and takes five.
fn run_eyelid_steps(service: &CalibrationService, runtime: &mut Runtime) {
    let mut t = 0.0;

    for _ in 0..3 {
        t = drive(runtime, t, 1.0);
        assert!(service.confirm_step_at(t), "the step at {t} s waits");
        t = drive(runtime, t, 5.0);
    }
    drive(runtime, t, 0.5);
}

/// A service on which the eyelid job has run to its end.
fn after_eyelid_job() -> CalibrationService {
    let service = in_memory();
    let mut runtime = service.runtime_with_tracking(7, Box::new(EyelidSteps));

    service
        .start_job_at("eyelid", JobKind::Eyelid, 0.0)
        .expect("starts");
    run_eyelid_steps(&service, &mut runtime);

    service
}

/// Starts an eyelid job at 0 and returns its id.
fn start_eyelid(service: &CalibrationService) -> u64 {
    service
        .start_job_with("eyelid", JobKind::Eyelid, |item, base, calibration| {
            Job::start(JobKind::Eyelid, item, base, &calibration.global, 0.0)
        })
        .expect("starts")
}

#[test]
fn an_eyelid_job_waits_until_its_step_is_confirmed() {
    // Property: however long the user reads, the job stays at its first step with nothing
    // measured; the confirmation starts it, and only once.
    let service = in_memory();
    let mut runtime = service.runtime_with_tracking(7, Box::new(EyelidSteps));
    let job = start_eyelid(&service);

    let t = drive(&mut runtime, 0.0, 60.0);
    let step = service.job_step(job).expect("still running");
    assert_eq!((step.index, step.started), (0, None));

    assert!(service.confirm_step_at(t));
    assert_eq!(service.job_step(job).expect("running").started, Some(t));
    assert!(!service.confirm_step_at(t + 1.0), "the step runs already");
}

#[test]
fn a_followed_job_can_be_failed_only_while_it_runs() {
    // Property: a job is known by its id: failing one that was replaced leaves the new one
    // running, and a failed job frees the item without anything to undo.
    let service = in_memory();
    let old = start_eyelid(&service);
    service.cancel_job();
    let new = start_eyelid(&service);

    service.fail_job(old, "gone");
    assert!(service.job_step(old).is_none());
    assert!(service.job_step(new).is_some());

    service.fail_job(new, "gone");
    assert!(service.job_step(new).is_none());
    assert!(!service.confirm_step(), "no job waits");
    assert!(service.undo_job("eyelid").is_err());
    start_eyelid(&service);
}

#[test]
fn the_gaze_tap_shows_each_tracked_eye() {
    // Property: after ticks, the tap holds each eye's final gaze inside the output
    // range, with the gaze full scale.
    let service = in_memory();
    let mut runtime = service.runtime(7);
    drive(&mut runtime, 0.0, 0.5);

    let (gaze, full_scale) = service.gaze();
    assert_eq!(full_scale, 30.0);
    for eye in gaze {
        let [x, y] = eye.expect("the simulation tracks both eyes");
        assert!((-1.0..=1.0).contains(&x) && (-1.0..=1.0).contains(&y));
    }
}

#[test]
fn no_gaze_run_file_is_kept_while_saving_is_off() {
    // Property: saving starts off, so a finished check writes no gaze runs folder.
    let dir = TempDir::new("gaze_runs_off");
    let service = CalibrationService::new(&dir.0);
    let mut runtime = service.runtime(7);
    let windows: Vec<DotWindow> = (0..3)
        .map(|i| DotWindow {
            from: f64::from(i) + 0.2,
            to: f64::from(i) + 1.0,
            targets: [[0.0, 0.0]; 2],
        })
        .collect();

    service
        .start_job_with("gaze", JobKind::GazeCheck, |item, base, _| {
            Job::start_check(item, base, windows, 30.0, 0.0)
        })
        .expect("start");
    drive(&mut runtime, 0.0, 4.0);

    // Only a finished job leaves an undo snapshot.
    assert!(service.undo_job("gaze").is_ok(), "the check has finished");
    assert!(!dir.0.join(GAZE_RUNS_DIR).exists());
}

#[test]
fn a_check_leaves_a_gaze_run_file() {
    // Property: with saving on, a finished check keeps its record as a new file in
    // the gaze runs folder, named after the run's start time, and a second run with
    // the same time gets its own file instead of overwriting the first.
    let dir = TempDir::new("gaze_runs");
    let service = CalibrationService::new(&dir.0);
    service.set_save_gaze_runs(true);
    let mut runtime = service.runtime(7);
    let windows: Vec<DotWindow> = (0..3)
        .map(|i| DotWindow {
            from: f64::from(i) + 0.2,
            to: f64::from(i) + 1.0,
            targets: [[0.0, 0.0]; 2],
        })
        .collect();
    let context = RunContext {
        started_unix_ms: Some(42),
        ..RunContext::default()
    };

    let mut t = 0.0;
    for _ in 0..2 {
        service
            .start_job_with("gaze", JobKind::GazeCheck, |item, base, _| {
                let windows = windows
                    .iter()
                    .map(|window| DotWindow {
                        from: window.from + t,
                        to: window.to + t,
                        ..*window
                    })
                    .collect();

                Job::start_check(item, base, windows, 30.0, t)
                    .map(|job| job.with_run_context(context.clone()))
            })
            .expect("start");
        t = drive(&mut runtime, t, 4.0);
    }

    let folder = dir.0.join(GAZE_RUNS_DIR);
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .expect("folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, ["run-42-1.json", "run-42.json"]);

    let text = std::fs::read_to_string(folder.join("run-42.json")).expect("read");
    let run: GazeRun = serde_json::from_str(&text).expect("parse");
    assert_eq!(run.context.started_unix_ms, Some(42));
    assert!(
        run.eyes
            .iter()
            .all(|eye| eye.check.len() == 3 && eye.dots.is_empty())
    );
    assert!(!run.eyes.is_empty());
}

#[test]
fn edits_during_a_job_stay() {
    // Property: a finished job changes only what it measured. Edits of the same item
    // made while it ran stay, also a curve the job doesn't touch, and undo goes back
    // to the item with those edits.
    let service = in_memory();
    let mut runtime = service.runtime(7);
    service.edit(short_recenter(), true).expect("edits");
    service
        .start_job_at("gaze", JobKind::Recenter, 0.0)
        .expect("starts");
    drive(&mut runtime, 0.0, 0.5);

    let curve = vec![
        calib::Point::new(-1.0, -1.0),
        calib::Point::new(0.0, 0.0),
        calib::Point::new(0.5, 0.8),
        calib::Point::new(1.0, 1.0),
    ];
    let edited = AxisParams {
        range: [-0.6, 0.6],
        curve,
        symmetric: false,
        ..service.calibration().items["gaze"].sides["left"].axes["x"].clone()
    };
    service
        .edit(
            CalibrationEdit::Axis {
                item: "gaze".to_owned(),
                side: "left".to_owned(),
                axis: "x".to_owned(),
                params: edited,
            },
            true,
        )
        .expect("edits");
    service
        .edit(
            CalibrationEdit::Mode {
                item: "gaze".to_owned(),
                side: "right".to_owned(),
                mode: MapMode::Graph,
            },
            true,
        )
        .expect("edits");
    let before = service.calibration().items["gaze"].clone();
    drive(&mut runtime, 0.5, 1.5);

    let after = service.calibration().items["gaze"].clone();
    assert_ne!(
        after.sides["left"].axes["x"].center, before.sides["left"].axes["x"].center,
        "the job moved the center"
    );
    assert_eq!(
        AxisParams {
            center: before.sides["left"].axes["x"].center,
            ..after.sides["left"].axes["x"].clone()
        },
        before.sides["left"].axes["x"]
    );
    assert_eq!(after.sides["right"].mode, MapMode::Graph);

    service.undo_job("gaze").expect("undoes");
    assert_eq!(service.calibration().items["gaze"], before);
}

#[test]
fn a_reset_ends_the_job_of_its_item() {
    // Property: resetting the item a job runs on ends the job, so the reset is not
    // undone when the job would finish; a job on another item goes on.
    let service = in_memory();
    let mut runtime = service.runtime(7);
    service.edit(short_recenter(), true).expect("edits");
    let reset = |item: &str| CalibrationEdit::ResetItem {
        item: item.to_owned(),
    };

    service
        .start_job_at("gaze", JobKind::Recenter, 0.0)
        .expect("starts");
    service.edit(reset("gaze"), true).expect("resets");
    let t = drive(&mut runtime, 0.0, 2.0);
    assert_eq!(center_of(&service), 0.0);

    service
        .start_job_at("gaze", JobKind::Recenter, t)
        .expect("the earlier job has ended");
    service.edit(reset("eyelid"), true).expect("resets");
    drive(&mut runtime, t, 2.0);
    assert_ne!(center_of(&service), 0.0);
}
