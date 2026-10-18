//! Capture control and the synthetic camera data path.

mod common;

use std::time::Duration;

use common::*;
use protocol::{CaptureState, RequestKind, S2C};

/// Frames per stream a test waits for.
const FRAMES: usize = 4;

/// Starts capture and returns the epoch of `EPOCH_STARTED`.
fn start(pc: &mut Pc, kind: RequestKind) -> u16 {
    match pc.call(kind) {
        S2C::EpochStarted { epoch, .. } => epoch,
        other => panic!("expected EPOCH_STARTED, got {other:?}"),
    }
}

/// Asserts that the first `FRAMES` decoded frames of every stream are exactly
/// the reconstruction of the synthetic frames 0, 1, 2, ...
fn assert_frames_are_exact(rx: &DataRx) {
    for stream in 0..3u8 {
        for (index, frame) in rx.frames[usize::from(stream)]
            .iter()
            .take(FRAMES)
            .enumerate()
        {
            assert_eq!(
                frame.pixels,
                expected_frame(stream, index as u64),
                "stream {stream} frame {index} differs"
            );
        }
    }
}

#[test]
fn start_streams_exact_frames_on_all_cameras() {
    // Property: after START the decoded frames equal the reconstruction of the
    // synthetic frames, in order, for each of the three cameras.
    let (rig, mut pc) = connected(|_| {});

    let epoch = start(&mut pc, RequestKind::Start);
    assert_eq!(epoch, 1);

    let mut rx = DataRx::new();
    rx.start_epoch(epoch);
    rx.pump(&pc.data, Duration::from_secs(10), |rx| {
        rx.have_frames(FRAMES)
    });

    assert!(
        rx.have_frames(FRAMES),
        "frames: {:?}",
        rx.frames.each_ref().map(Vec::len)
    );
    assert_frames_are_exact(&rx);
    assert_eq!(rx.bad_datagrams, 0);
    assert!(rx.restarts.is_empty());

    let stats = rig.sim.stats();
    assert_eq!(stats.capture_state, CaptureState::Running);
    assert_eq!(stats.epoch, 1);
    assert!(stats.records_sent.iter().all(|&n| n > 0));
}

#[test]
fn restart_and_stop_manage_epochs_and_data() {
    // Property: RESTART starts a new epoch whose sequences and frames begin
    // again; STOP halts the data; START while running behaves like RESTART.
    let (rig, mut pc) = connected(|_| {});

    assert_eq!(start(&mut pc, RequestKind::Start), 1);
    assert_eq!(start(&mut pc, RequestKind::Restart), 2);
    assert_eq!(start(&mut pc, RequestKind::Start), 3);

    let mut rx = DataRx::new();
    rx.start_epoch(3);
    rx.pump(&pc.data, Duration::from_secs(10), |rx| {
        rx.have_frames(FRAMES)
    });
    assert!(rx.have_frames(FRAMES));
    assert_frames_are_exact(&rx);

    match pc.call(RequestKind::Stop) {
        S2C::Ack { result, .. } => assert!(result.is_empty()),
        other => panic!("expected ACK, got {other:?}"),
    }
    assert_eq!(rig.sim.stats().capture_state, CaptureState::Stopped);

    // Records already in flight may still arrive; after that the stream is quiet.
    std::thread::sleep(Duration::from_millis(200));
    drain(&pc.data);
    assert!(recv_datagram(&pc.data, Duration::from_millis(400)).is_none());

    // The epoch survives STOP and the next START continues the numbering.
    assert_eq!(start(&mut pc, RequestKind::Start), 4);
}
