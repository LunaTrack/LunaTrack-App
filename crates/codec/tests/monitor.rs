//! Restart policy tests for `LossMonitor`.

use codec::{LossMonitor, LossPolicy, RestartReason};

/// A started monitor with the default policy.
fn started(now_ms: u64) -> LossMonitor {
    let mut monitor = LossMonitor::new(LossPolicy::default());
    monitor.start(now_ms);
    monitor
}

// Discards at or below the ratio never request a restart.
#[test]
fn below_threshold_no_restart() {
    let mut monitor = started(0);

    // 3 discarded out of 10 is exactly 30%, which is allowed.
    for i in 0..7 {
        monitor.frame_decoded(0, 100 + i * 10);
    }
    for i in 0..3 {
        monitor.frame_discarded(0, 200 + i * 10);
    }
    monitor.frame_decoded(1, 250);
    monitor.frame_decoded(2, 250);

    assert_eq!(monitor.check(300), None);
    assert_eq!(monitor.window_counts(0), (7, 3));
}

// More than 30% discarded with enough frames in the window requests a restart.
#[test]
fn ratio_over_threshold_requests_restart() {
    let mut monitor = started(0);

    for i in 0..6 {
        monitor.frame_decoded(1, 100 + i * 10);
    }
    for i in 0..4 {
        monitor.frame_discarded(1, 200 + i * 10);
    }
    monitor.frame_decoded(0, 250);
    monitor.frame_decoded(2, 250);

    assert_eq!(
        monitor.check(300),
        Some(RestartReason::LossRate {
            stream: 1,
            discarded: 4,
            total: 10
        })
    );
}

// The ratio is not judged below min_frames, even when every frame was lost;
// the fourth frame makes the window judgeable.
#[test]
fn ratio_needs_min_frames() {
    let mut monitor = started(0);

    monitor.frame_decoded(1, 10);
    monitor.frame_decoded(2, 10);
    for i in 0..3 {
        monitor.frame_discarded(0, 10 + i);
    }

    // Three discards on stream 0: too few frames to judge the rate.
    assert_eq!(monitor.check(20), None);

    monitor.frame_discarded(0, 21);

    assert_eq!(
        monitor.check(22),
        Some(RestartReason::LossRate {
            stream: 0,
            discarded: 4,
            total: 4
        })
    );
}

// Events older than the window no longer count.
#[test]
fn window_prunes_old_events() {
    let mut monitor = started(0);

    for i in 0..5 {
        monitor.frame_discarded(0, 10 + i);
    }
    monitor.frame_decoded(1, 1900);
    monitor.frame_decoded(2, 1900);
    monitor.frame_decoded(0, 1900);

    // At 2100 the discards (t <= 14) are 2086+ ms old and pruned.
    assert_eq!(monitor.check(2100), None);
    assert_eq!(monitor.window_counts(0), (1, 0));
}

// A stream without a decoded frame for stall_ms requests a restart, reporting
// the silent time; a decoded frame resets that clock.
#[test]
fn stall_after_silence() {
    let mut monitor = started(1000);

    monitor.frame_decoded(0, 1500);
    monitor.frame_decoded(1, 1500);

    assert_eq!(monitor.check(1999), None);
    assert_eq!(
        monitor.check(2000),
        Some(RestartReason::Stall {
            stream: 2,
            since_ms: 1000
        })
    );

    monitor.frame_decoded(2, 2000);
    assert_eq!(monitor.check(2000), None);
}

// Discarded frames do not count as progress for the stall clock.
#[test]
fn discards_do_not_reset_stall() {
    let mut monitor = started(0);

    monitor.frame_decoded(1, 900);
    monitor.frame_decoded(2, 900);
    monitor.frame_discarded(0, 900);

    assert_eq!(
        monitor.check(1000),
        Some(RestartReason::Stall {
            stream: 0,
            since_ms: 1000
        })
    );
}

// While stopped no restart is ever requested; start() clears history and
// restarts the stall clocks.
#[test]
fn stop_suppresses_and_start_resets() {
    let mut monitor = LossMonitor::new(LossPolicy::default());

    // Never started: silent.
    assert_eq!(monitor.check(10_000), None);

    monitor.start(0);
    monitor.stop();
    assert_eq!(monitor.check(10_000), None);

    for i in 0..5 {
        monitor.frame_discarded(0, 10_000 + i);
    }
    monitor.start(10_100);

    assert_eq!(monitor.window_counts(0), (0, 0));
    assert_eq!(monitor.check(10_200), None);
    assert!(matches!(
        monitor.check(11_100),
        Some(RestartReason::Stall { .. })
    ));
}

// Out-of-range stream ids are ignored without panicking.
#[test]
fn bad_stream_id_is_ignored() {
    let mut monitor = started(0);

    monitor.frame_decoded(3, 10);
    monitor.frame_discarded(255, 10);

    assert_eq!(monitor.window_counts(3), (0, 0));
    assert_eq!(monitor.window_counts(0), (0, 0));
    assert_eq!(monitor.check(10), None);
}
