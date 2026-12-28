//! The tracker end to end: worker threads, loads, staleness, views and shutdown.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use calib::{AxisKey, RawSource};
use tracking::adapter::{ModelKind, TrackingSlot};
use tracking::frames::{CameraRole, FRAME_PIXELS, Pixels};
use tracking::preprocess::Crop;
use tracking::runtime::{self, Provider};
use tracking::service::Tracker;
use tracking::source::TrackingSource;
use tracking::worker::{LoadRequest, SlotState};

/// How long any wait may last before the test fails.
const LIMIT: Duration = Duration::from_secs(5);

fn fixture(name: &str) -> Vec<u8> {
    // Cargo runs tests from its own folders, so the DLLs aren't beside them.
    if let Some(dir) = option_env!("TRACKING_RUNTIME_DIR") {
        runtime::set_library_dir(dir);
    }

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.onnx"));

    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// A load on the CPU with one thread.
fn request(kind: ModelKind, name: &str) -> LoadRequest {
    LoadRequest {
        kind,
        bytes: Arc::from(fixture(name)),
        provider: Provider::Cpu,
        cpu_threads: 1,
        cheek: None,
    }
}

/// A tracker with its threads started.
fn spawned() -> Tracker {
    let tracker = Tracker::default();
    tracker.spawn().unwrap();

    tracker
}

/// Polls `condition` every 5 ms until it holds or `limit` passes.
fn wait_until(mut condition: impl FnMut() -> bool, limit: Duration) -> bool {
    let end = Instant::now() + limit;

    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }

        thread::sleep(Duration::from_millis(5));
    }
}

/// A frame where every pixel has the same value.
fn uniform(value: u8) -> Box<Pixels> {
    vec![value; FRAME_PIXELS]
        .into_boxed_slice()
        .try_into()
        .unwrap()
}

/// A frame of zeros with one pixel set.
fn with_pixel(index: usize, value: u8) -> Box<Pixels> {
    let mut pixels = uniform(0);
    pixels[index] = value;

    pixels
}

fn jaw_open() -> AxisKey {
    AxisKey::new("jaw_open", "center", "openness")
}

fn gaze(side: &str, axis: &str) -> AxisKey {
    AxisKey::new("gaze", side, axis)
}

// With no model loaded, frames change nothing: the slot stays off and no axis is active.
#[test]
fn no_model_means_no_results() {
    let tracker = spawned();
    let mut source = tracker.source(Instant::now());

    for _ in 0..20 {
        tracker.publish_frame(2, &uniform(51));
        thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(tracker.status(TrackingSlot::Face).state, SlotState::Off);
    assert!(source.drain(0.0).is_empty());
    assert!(source.active().expect("a mask").is_empty());

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A face model turns a published frame into values, stamped with the frame's time,
// with only its own axes active.
#[test]
fn face_model_reports_its_values() {
    let tracker = spawned();
    tracker.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    let mut source = tracker.source(Instant::now());
    let mut reading = None;

    let arrived = wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(4, 51));

            for (time, frame) in source.drain(0.0) {
                if let Some(value) = frame.get(&jaw_open()) {
                    reading = Some((time, value));
                }
            }

            reading.is_some()
        },
        LIMIT,
    );

    assert!(arrived, "no face result within 5 s");

    let (time, value) = reading.expect("a reading");
    assert!((value - 0.2).abs() < 1e-3, "jaw_open was {value}");
    assert!((0.0..5.0).contains(&time), "time was {time}");

    let active = source.active().expect("a mask");
    assert!(active.contains(&jaw_open()));
    assert!(!active.iter().any(|key| key.item == "gaze"));

    assert_eq!(
        tracker.status(TrackingSlot::Face).provider,
        Some(Provider::Cpu)
    );

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// Times from successive frames strictly increase, so a filter never sees time stand still.
#[test]
fn result_times_strictly_increase() {
    let tracker = spawned();
    tracker.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    let mut source = tracker.source(Instant::now());
    let mut times = Vec::new();

    let enough = wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(4, 51));
            times.extend(source.drain(0.0).into_iter().map(|(time, _)| time));

            times.len() >= 8
        },
        LIMIT,
    );

    assert!(enough, "only {} results within 5 s", times.len());
    assert!(
        times.windows(2).all(|pair| pair[0] < pair[1]),
        "times did not strictly increase: {times:?}"
    );

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A reload drops results of the old model, including ones queued before it.
#[test]
fn reload_drops_queued_results() {
    let tracker = spawned();
    tracker.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    // Nothing drains these, so old results pile up in the queue.
    for _ in 0..40 {
        tracker.publish_frame(2, &with_pixel(4, 51));
        thread::sleep(Duration::from_millis(10));
    }

    tracker.load(request(ModelKind::BabbleFace, "face"));

    // Frame 51 is still in the slot, so publish a new value straight away. The new
    // session then can't read the old frame.
    tracker.publish_frame(2, &with_pixel(4, 102));

    let mut source = tracker.source(Instant::now());
    let mut after_reload = Vec::new();

    // The first drain after the reload holds no old value.
    after_reload.extend(
        source
            .drain(0.0)
            .iter()
            .filter_map(|(_, frame)| frame.get(&jaw_open())),
    );

    let arrived = wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(4, 102));
            after_reload.extend(
                source
                    .drain(0.0)
                    .iter()
                    .filter_map(|(_, frame)| frame.get(&jaw_open())),
            );

            after_reload.iter().any(|value| (value - 0.4).abs() < 1e-3)
        },
        LIMIT,
    );

    assert!(arrived, "no new-model result within 5 s");
    assert!(
        after_reload.iter().all(|value| (value - 0.2).abs() > 0.1),
        "an old value came out after the reload: {after_reload:?}"
    );

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// Unloading clears the status and the axes, and later frames give nothing.
#[test]
fn unload_clears_status_and_axes() {
    let tracker = spawned();
    tracker.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    let mut source = tracker.source(Instant::now());
    assert!(wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(4, 51));
            source.drain(0.0);

            source
                .active()
                .is_some_and(|active| active.contains(&jaw_open()))
        },
        LIMIT,
    ));

    tracker.unload(TrackingSlot::Face);

    let status = tracker.status(TrackingSlot::Face);
    assert_eq!(status.state, SlotState::Off);
    assert!(status.kind.is_none());

    // Frames after the unload give nothing, and the axes go inactive on the next drain.
    let mut later = 0;
    for _ in 0..30 {
        tracker.publish_frame(2, &with_pixel(4, 51));
        later += source.drain(0.0).len();
        thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(later, 0, "results came out after the unload");
    assert!(source.active().expect("a mask").is_empty());

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// An eye whose camera went quiet drops out of the active axes, and comes back once
// its frames do.
#[test]
fn stale_eye_leaves_active_axes() {
    let tracker = spawned();
    tracker.load(request(ModelKind::EtvrNext, "next_stereo"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Eye).state == SlotState::Running,
        LIMIT
    ));

    let left = [gaze("left", "x"), gaze("left", "y")];
    let right = [gaze("right", "x"), gaze("right", "y")];
    let mut source = tracker.source(Instant::now());

    assert!(wait_until(
        || {
            tracker.publish_frame(0, &uniform(150));
            tracker.publish_frame(1, &uniform(50));
            source.drain(0.0);

            let active = source.active().expect("a mask");
            left.iter().chain(&right).all(|key| active.contains(key))
        },
        LIMIT,
    ));

    // Only the left camera for longer than the stale limit.
    let until = Instant::now() + Duration::from_millis(400);
    while Instant::now() < until {
        tracker.publish_frame(0, &uniform(150));
        source.drain(0.0);
        thread::sleep(Duration::from_millis(10));
    }

    let active = source.active().expect("a mask");
    assert!(
        left.iter().all(|key| active.contains(key)),
        "left went inactive"
    );
    assert!(
        right.iter().all(|key| !active.contains(key)),
        "right stayed active"
    );

    // The right camera's frames bring its axes back.
    assert!(wait_until(
        || {
            tracker.publish_frame(1, &uniform(50));
            source.drain(0.0);

            let active = source.active().expect("a mask");
            right.iter().all(|key| active.contains(key))
        },
        LIMIT,
    ));

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A pause stops the runs and takes the axes away at once, while the model stays open.
// Resuming goes on with the next frame, without the one that came before the pause.
#[test]
fn pause_stops_the_runs_and_keeps_the_model() {
    let tracker = spawned();
    tracker.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    let mut source = tracker.source(Instant::now());
    let is_active = |source: &TrackingSource| {
        source
            .active()
            .is_some_and(|active| active.contains(&jaw_open()))
    };

    assert!(wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(4, 51));
            source.drain(0.0);

            is_active(&source)
        },
        LIMIT,
    ));

    tracker.set_paused(true);
    source.drain(0.0);

    assert!(tracker.is_paused());
    assert!(!is_active(&source), "the axes stayed after the pause");

    // A run that was under way may still end, so its result is let through first.
    thread::sleep(Duration::from_millis(100));
    source.drain(0.0);

    let mut later = 0;
    for _ in 0..30 {
        tracker.publish_frame(2, &with_pixel(4, 51));
        later += source.drain(0.0).len();
        thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(later, 0, "the model ran while paused");
    assert_eq!(tracker.status(TrackingSlot::Face).state, SlotState::Running);

    tracker.set_paused(false);

    let mut values = Vec::new();
    assert!(wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(4, 102));
            values.extend(
                source
                    .drain(0.0)
                    .iter()
                    .filter_map(|(_, frame)| frame.get(&jaw_open())),
            );

            !values.is_empty() && is_active(&source)
        },
        LIMIT,
    ));
    assert!(
        values.iter().all(|value| (value - 0.4).abs() < 1e-3),
        "a frame from before the resume was read: {values:?}"
    );

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A model chosen during a pause opens, but doesn't run until tracking goes on.
#[test]
fn model_loaded_while_paused_waits() {
    let tracker = spawned();
    tracker.set_paused(true);
    tracker.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    let mut source = tracker.source(Instant::now());
    let mut results = 0;
    for _ in 0..20 {
        tracker.publish_frame(2, &with_pixel(4, 51));
        results += source.drain(0.0).len();
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(results, 0, "the model ran while paused");

    tracker.set_paused(false);
    assert!(wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(4, 51));

            !source.drain(0.0).is_empty()
        },
        LIMIT,
    ));

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

/// The face fixture with a cheek puff model beside it, loaded and running.
fn with_cheek_model(cheek: Result<Arc<[u8]>, String>) -> Tracker {
    let tracker = spawned();
    tracker.load(LoadRequest {
        cheek: Some(cheek),
        ..request(ModelKind::BabbleFace, "face")
    });
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    tracker
}

/// Publishes `frame` until both cheeks were read from it, and returns them.
fn cheeks_of(tracker: &Tracker, frame: &Pixels) -> [f32; 2] {
    let mut source = tracker.source(Instant::now());
    let mut cheeks = None;

    let arrived = wait_until(
        || {
            tracker.publish_frame(2, frame);

            for (_, values) in source.drain(0.0) {
                let read = |side| values.get(&AxisKey::new("cheek_puff", side, "amount"));
                cheeks = read("left").zip(read("right"));
            }

            cheeks.is_some()
        },
        LIMIT,
    );
    assert!(arrived, "no face result within 5 s");

    let (left, right) = cheeks.expect("both cheeks");

    [left, right]
}

// The second model's cheeks count only while the mouth looks pulled to one side, and then
// only for the cheek away from it. Until then that model doesn't even run.
#[test]
fn cheek_model_fills_only_the_far_cheek() {
    let tracker = with_cheek_model(Ok(Arc::from(fixture("face_second_row"))));

    // "face" reads the first row and the cheek model the second: both of its cheeks are 0.8.
    let mut frame = uniform(0);
    frame[224] = 204;
    frame[225] = 204;

    assert_eq!(cheeks_of(&tracker, &frame), [0.0, 0.0]);
    assert_eq!(tracker.stats(TrackingSlot::Face).cheek_runs, Some(0.0));

    // Output 13 is the mouth to the right, so the left cheek may be puffed.
    frame[13] = 204;

    let [left, right] = cheeks_of(&tracker, &frame);
    assert!((left - 0.8).abs() < 1e-3, "left was {left}");
    assert_eq!(right, 0.0);
    assert!(
        tracker
            .stats(TrackingSlot::Face)
            .cheek_runs
            .is_some_and(|share| share > 0.0)
    );
    assert_eq!(tracker.status(TrackingSlot::Face).cheek_error, None);

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A cheek model that can't be read or opened is reported, and the face runs without it.
#[test]
fn unusable_cheek_model_leaves_the_face_running() {
    let wrong_side = with_cheek_model(Ok(Arc::from(fixture("face_wrong_side"))));
    let status = wrong_side.status(TrackingSlot::Face);

    assert!(
        status
            .cheek_error
            .is_some_and(|message| message.contains("256"))
    );
    assert_eq!(cheeks_of(&wrong_side, &with_pixel(13, 204)), [0.0, 0.0]);
    assert_eq!(wrong_side.stats(TrackingSlot::Face).cheek_runs, None);
    assert!(wrong_side.shutdown(Duration::from_secs(2)));

    let unread = with_cheek_model(Err("no such file".to_owned()));

    assert_eq!(
        unread.status(TrackingSlot::Face).cheek_error.as_deref(),
        Some("no such file")
    );
    assert!(unread.shutdown(Duration::from_secs(2)));
}

// A cheek model that fails on every run is given up and reported, and the face goes on.
#[test]
fn breaking_cheek_model_is_given_up() {
    let tracker = with_cheek_model(Ok(Arc::from(fixture("face_short_output"))));
    let pulled = with_pixel(13, 204);

    let given_up = wait_until(
        || {
            tracker.publish_frame(2, &pulled);

            tracker.status(TrackingSlot::Face).cheek_error.is_some()
        },
        LIMIT,
    );

    assert!(given_up, "the cheek model was never given up");
    assert_eq!(cheeks_of(&tracker, &pulled), [0.0, 0.0]);
    assert_eq!(tracker.status(TrackingSlot::Face).state, SlotState::Running);

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

/// Loads a model whose every run fails, and waits for the slot to stop.
fn assert_run_errors_stop_the_slot(provider: Provider) {
    let tracker = spawned();
    tracker.load(LoadRequest {
        provider,
        ..request(ModelKind::EtvrLeap, "leap_short_output")
    });

    let failed = wait_until(
        || {
            tracker.publish_frame(0, &uniform(128));
            tracker.publish_frame(1, &uniform(128));

            matches!(
                tracker.status(TrackingSlot::Eye).state,
                SlotState::Failed(_)
            )
        },
        LIMIT,
    );
    assert!(failed, "the slot never failed");

    let status = tracker.status(TrackingSlot::Eye);
    let SlotState::Failed(message) = &status.state else {
        panic!("state was {:?}", status.state);
    };
    assert!(!message.is_empty());
    assert_eq!(status.provider, None);

    let mut source = tracker.source(Instant::now());
    source.drain(0.0);
    assert!(source.active().expect("a mask").is_empty());

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A model that keeps failing on the CPU has nowhere to go, so its slot stops and says
// why, and its axes leave the mask.
#[test]
fn run_errors_stop_the_slot() {
    assert_run_errors_stop_the_slot(Provider::Cpu);
}

// On the GPU the same errors first move the session to the CPU, where they stop it, so
// this ends without a thread stuck on a dead session.
#[test]
fn run_errors_on_the_gpu_end_on_the_cpu() {
    assert_run_errors_stop_the_slot(Provider::DirectMl);
}

// A file the slot refuses fails at load, and no results come.
#[test]
fn refused_file_fails_at_load() {
    let tracker = spawned();
    tracker.load(request(ModelKind::EtvrLeap, "face"));

    let failed = wait_until(
        || {
            tracker.publish_frame(0, &uniform(128));
            tracker.publish_frame(1, &uniform(128));

            matches!(
                tracker.status(TrackingSlot::Eye).state,
                SlotState::Failed(_)
            )
        },
        LIMIT,
    );
    assert!(failed, "the refused file never failed");

    let status = tracker.status(TrackingSlot::Eye);
    let SlotState::Failed(message) = &status.state else {
        panic!("state was {:?}", status.state);
    };
    assert!(!message.is_empty());
    assert_eq!(status.provider, None);

    let mut source = tracker.source(Instant::now());
    for _ in 0..10 {
        tracker.publish_frame(0, &uniform(128));
        assert!(source.drain(0.0).is_empty());
        thread::sleep(Duration::from_millis(10));
    }

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// A crop turns the frame before the model reads it: a half turn moves the last pixel
// to the first, so the first output reads it.
#[test]
fn crop_turns_the_frame_before_the_model() {
    let tracker = spawned();
    tracker.set_crop(
        CameraRole::Face,
        Crop {
            angle_deg: 180.0,
            ..Crop::FULL
        },
    );

    tracker.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    let cheek = AxisKey::new("cheek_puff", "left", "amount");
    let mut source = tracker.source(Instant::now());
    let mut reading = None;

    let arrived = wait_until(
        || {
            tracker.publish_frame(2, &with_pixel(FRAME_PIXELS - 1, 51));

            for (_, frame) in source.drain(0.0) {
                if let Some(value) = frame.get(&cheek) {
                    reading = Some(value);
                }
            }

            reading.is_some()
        },
        LIMIT,
    );

    assert!(arrived, "no face result within 5 s");

    let value = reading.expect("a reading");
    assert!((value - 0.2).abs() < 1e-3, "cheek_puff left was {value}");

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// LEAP's points reach the tracker per camera, count up with each run, go stale with
// time, and go away with the model.
#[test]
fn landmarks_follow_the_model() {
    let tracker = spawned();
    assert!(
        tracker
            .landmarks(CameraRole::LeftEye, Instant::now())
            .is_none()
    );

    tracker.load(request(ModelKind::EtvrLeap, "leap"));
    assert!(wait_until(
        || tracker.status(TrackingSlot::Eye).state == SlotState::Running,
        LIMIT
    ));

    let mut first = None;
    let found = wait_until(
        || {
            tracker.publish_frame(0, &uniform(0));
            first = tracker.landmarks(CameraRole::LeftEye, Instant::now());

            first.is_some()
        },
        LIMIT,
    );
    assert!(found, "no landmarks within 5 s");

    let first = first.expect("landmarks");
    assert_eq!(first.points, [[0.0; 2]; 7]);
    assert!(
        tracker
            .landmarks(CameraRole::RightEye, Instant::now())
            .is_none(),
        "the right eye had no frame"
    );
    assert!(
        tracker
            .landmarks(CameraRole::LeftEye, first.arrived + Duration::from_secs(1))
            .is_none(),
        "old landmarks are not shown"
    );

    let newer = wait_until(
        || {
            tracker.publish_frame(0, &uniform(0));
            tracker
                .landmarks(CameraRole::LeftEye, Instant::now())
                .is_some_and(|next| next.seq > first.seq)
        },
        LIMIT,
    );
    assert!(newer, "a later run gives a later set");

    tracker.unload(TrackingSlot::Eye);
    assert!(
        tracker
            .landmarks(CameraRole::LeftEye, Instant::now())
            .is_none()
    );

    assert!(tracker.shutdown(Duration::from_secs(2)));
}

// Shutdown ends both threads, with or without a model, and a second call still says yes.
#[test]
fn shutdown_ends_both_threads() {
    let loaded = spawned();
    loaded.load(request(ModelKind::BabbleFace, "face"));
    assert!(wait_until(
        || loaded.status(TrackingSlot::Face).state == SlotState::Running,
        LIMIT
    ));

    assert!(loaded.shutdown(Duration::from_secs(2)));
    assert!(loaded.shutdown(Duration::from_secs(2)));

    let idle = spawned();
    assert!(idle.shutdown(Duration::from_secs(2)));
    assert!(idle.shutdown(Duration::from_secs(2)));

    // A tracker whose threads never started has nothing to wait for.
    let never = Tracker::default();
    assert!(never.shutdown(Duration::from_secs(2)));
}
