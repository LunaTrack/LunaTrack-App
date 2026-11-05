//! The app's side of tracking: frames reaching the tap, and camera views as models read them.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use client::FrameUpdate;
use codec::FRAME_PIXELS;
use lunatrack_lib::frames::{FrameHub, FrameTap};
use lunatrack_lib::settings::CameraView;
use lunatrack_lib::tracking::{TrackingService, view_of};

fn frame(stream: u8, frame_index: u64) -> FrameUpdate {
    FrameUpdate {
        stream,
        epoch: 1,
        frame_index,
        pixels: Box::new([0; FRAME_PIXELS]),
    }
}

fn view(rotation_deg: i32, zoom_percent: i32, pad_color: &str) -> CameraView {
    CameraView {
        rotation_deg,
        zoom_percent,
        pad_color: pad_color.to_owned(),
    }
}

// Tracking must run with the UI on any page, so the tap can't depend on a subscriber.
#[test]
fn tap_sees_frames_with_no_subscriber() {
    let (frames_tx, frames_rx) = mpsc::channel();
    let hub = FrameHub::start(frames_rx);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let tap: FrameTap = {
        let seen = Arc::clone(&seen);

        Arc::new(move |frame: &FrameUpdate| {
            seen.lock()
                .expect("lock")
                .push((frame.stream, frame.frame_index));
        })
    };
    hub.set_tap(tap);

    frames_tx.send(frame(2, 7)).expect("send");
    frames_tx.send(frame(0, 8)).expect("send");

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && seen.lock().expect("lock").len() < 2 {
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(*seen.lock().expect("lock"), [(2, 7), (0, 8)]);
}

// Golden values from the Rec. 601 weights, the same gray a canvas would give.
#[test]
fn pad_color_becomes_gray() {
    let luma = |color| view_of(&view(0, 100, color)).pad_luma;

    assert_eq!(luma("#000000"), 0);
    assert_eq!(luma("#ffffff"), 255);
    assert_eq!(luma("#ff0000"), 76);
    assert_eq!(luma("#00ff00"), 150);
    assert_eq!(luma("#0000ff"), 29);
}

// Rotation and zoom pass through as the Tracking page shows them.
#[test]
fn view_keeps_rotation_and_zoom() {
    let view = view_of(&view(90, 150, "#000000"));

    assert_eq!(view.rotation_deg, 90);
    assert_eq!(view.zoom_percent, 150);
}

// A service whose threads never started, as in the failed app state, ends at once.
#[test]
fn shutdown_without_threads_returns() {
    let service = TrackingService::new(&[
        view(0, 100, "#000000"),
        view(0, 100, "#000000"),
        view(0, 100, "#000000"),
    ]);

    service.shutdown();
}
