//! Restart policy tests for `StreamLossMonitor`.

use codec::{LossPolicy, RestartReason, StreamLossMonitor};

/// Stream id the monitors under test report.
const STREAM: u8 = 1;

/// A started monitor with the default policy.
fn started(now_ms: u64) -> StreamLossMonitor {
    let mut monitor = StreamLossMonitor::new(STREAM, LossPolicy::default());
    monitor.start(now_ms);
    monitor
}

// Discards at or below the ratio never request a restart.
#[test]
fn below_threshold_no_restart() {
    let mut monitor = started(0);

    // 3 discarded out of 10 is exactly 30%, which is allowed.
    for i in 0..7 {
        monitor.frames_decoded(100 + i * 10);
    }
    monitor.frames_discarded(3, 200);

    assert_eq!(monitor.check(300), None);
    assert_eq!(monitor.window_counts(), (7, 3));
}

// More than 30% discarded with enough frames in the window requests a restart,
// and a discard event counts as the number of frames it stands for.
#[test]
fn ratio_over_threshold_requests_restart() {
    let mut monitor = started(0);

    for i in 0..6 {
        monitor.frames_decoded(100 + i * 10);
    }
    monitor.frames_discarded(1, 200);
    monitor.frames_discarded(3, 210);

    assert_eq!(
        monitor.check(300),
        Some(RestartReason::LossRate {
            stream: STREAM,
            discarded: 4,
            total: 10
        })
    );
}

// The ratio is not judged below min_frames, even when every frame was lost;
// the tenth frame makes the window judgeable.
#[test]
fn ratio_needs_min_frames() {
    let mut monitor = started(0);

    monitor.frames_discarded(9, 10);

    // Nine discarded frames: too few to judge the rate.
    assert_eq!(monitor.check(20), None);

    monitor.frames_discarded(1, 21);

    assert_eq!(
        monitor.check(22),
        Some(RestartReason::LossRate {
            stream: STREAM,
            discarded: 10,
            total: 10
        })
    );
}

// Events older than the window no longer count, and the ones inside it do.
#[test]
fn window_prunes_old_events() {
    let mut monitor = started(0);

    monitor.frames_discarded(5, 10);
    monitor.frames_decoded(1900);

    // At 2100 the discards (t = 10) are 2090 ms old and pruned.
    assert_eq!(monitor.check(2100), None);
    assert_eq!(monitor.window_counts(), (1, 0));
}

// The chunk ratio fires only above the threshold: 10% exactly is allowed.
#[test]
fn chunk_loss_fires_above_ratio_only() {
    let mut monitor = started(0);

    monitor.frames_decoded(50);

    // 10 lost of 100 chunks is exactly 10%.
    monitor.chunks_received(90, 100);
    monitor.chunks_lost(10, 100);

    assert_eq!(monitor.check(200), None);
    assert_eq!(monitor.chunk_counts(), (90, 10));

    // 11 lost of 101 chunks is above it.
    monitor.chunks_lost(1, 210);

    assert_eq!(
        monitor.check(220),
        Some(RestartReason::ChunkLoss {
            stream: STREAM,
            lost: 11,
            total: 101
        })
    );
}

// The chunk ratio is not judged below min_chunks, even at a loss of 50%.
#[test]
fn chunk_loss_needs_min_chunks() {
    let mut monitor = started(0);

    monitor.frames_decoded(50);
    monitor.chunks_received(49, 100);
    monitor.chunks_lost(50, 100);

    // 99 chunks in the window: one short.
    assert_eq!(monitor.check(200), None);

    monitor.chunks_received(1, 210);

    assert_eq!(
        monitor.check(220),
        Some(RestartReason::ChunkLoss {
            stream: STREAM,
            lost: 50,
            total: 100
        })
    );
}

// Chunk counts live in time buckets: old buckets leave the window while newer
// ones stay, and a recycled bucket starts from zero.
#[test]
fn chunk_window_prunes_by_bucket() {
    let mut monitor = started(0);

    monitor.chunks_lost(40, 50);
    monitor.chunks_received(60, 1000);
    monitor.frames_decoded(1900);

    // At 2000 the first bucket (index 0) is 20 buckets old: out of the window.
    assert_eq!(monitor.check(2000), None);
    assert_eq!(monitor.chunk_counts(), (60, 0));

    // Time 2050 reuses the slot of bucket 0, which must not keep its 40 losses.
    monitor.chunks_received(5, 2050);

    assert_eq!(monitor.chunk_counts(), (65, 0));
    assert_eq!(monitor.check(2060), None);
}

// A frame-ratio violation is reported before a chunk-ratio one, and both
// before the stall.
#[test]
fn check_order_is_frames_chunks_stall() {
    let mut monitor = started(0);

    monitor.frames_discarded(10, 10);
    monitor.chunks_received(50, 10);
    monitor.chunks_lost(50, 10);

    // Everything is violated, and the silence is long enough for a stall.
    assert!(matches!(
        monitor.check(1500),
        Some(RestartReason::LossRate { .. })
    ));

    // Without the frame discards the chunk ratio comes before the stall.
    let mut monitor = started(0);

    monitor.chunks_received(50, 1400);
    monitor.chunks_lost(50, 1400);

    assert!(matches!(
        monitor.check(1500),
        Some(RestartReason::ChunkLoss { .. })
    ));
}

// A stream without a decoded frame for stall_ms requests a restart, reporting
// the silent time; a decoded frame resets that clock.
#[test]
fn stall_after_silence() {
    let mut monitor = started(1000);

    monitor.frames_decoded(1500);

    assert_eq!(monitor.check(2499), None);
    assert_eq!(
        monitor.check(2500),
        Some(RestartReason::Stall {
            stream: STREAM,
            since_ms: 1000
        })
    );

    monitor.frames_decoded(2500);
    assert_eq!(monitor.check(2500), None);
}

// Discarded frames do not count as progress for the stall clock.
#[test]
fn discards_do_not_reset_stall() {
    let mut monitor = started(0);

    monitor.frames_discarded(1, 900);

    assert_eq!(
        monitor.check(1000),
        Some(RestartReason::Stall {
            stream: STREAM,
            since_ms: 1000
        })
    );
}

// While stopped no restart is ever requested; start() clears history and
// restarts the stall clock.
#[test]
fn stop_suppresses_and_start_resets() {
    let mut monitor = StreamLossMonitor::new(STREAM, LossPolicy::default());

    // Never started: silent.
    assert_eq!(monitor.check(10_000), None);

    monitor.start(0);
    monitor.stop();
    assert_eq!(monitor.check(10_000), None);

    monitor.frames_discarded(5, 10_000);
    monitor.chunks_lost(5, 10_000);
    monitor.start(10_100);

    assert_eq!(monitor.window_counts(), (0, 0));
    assert_eq!(monitor.chunk_counts(), (0, 0));
    assert_eq!(monitor.check(10_200), None);
    assert!(matches!(
        monitor.check(11_100),
        Some(RestartReason::Stall { .. })
    ));
}

// A zero-length window and huge counts neither panic nor overflow.
#[test]
fn degenerate_policy_and_counts_are_safe() {
    let policy = LossPolicy {
        window_ms: 0,
        ..LossPolicy::default()
    };
    let mut monitor = StreamLossMonitor::new(STREAM, policy);

    monitor.start(0);
    monitor.frames_discarded(u32::MAX, 5);
    monitor.frames_discarded(u32::MAX, 6);

    assert_eq!(monitor.window_counts(), (0, u32::MAX));
}
