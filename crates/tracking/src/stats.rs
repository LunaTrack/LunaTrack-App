//! Rolling timings of a tracking slot.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::Serialize;

/// How far back the figures look.
const WINDOW: Duration = Duration::from_secs(2);

/// Mean and 95th percentile of a stage, in milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StageStats {
    pub mean_ms: f32,
    pub p95_ms: f32,
}

/// What the figures say right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotStats {
    /// Copying the frames and applying their views.
    pub prepare: StageStats,

    /// The model's own run time, all of a frame's runs together.
    pub run: StageStats,

    /// Everything else the adapter does, such as resizing and reading outputs.
    pub adapter: StageStats,

    /// From a frame's arrival to its values being ready.
    pub frame_age: StageStats,

    /// New frames per second, all of the slot's cameras together.
    pub input_hz: f32,

    /// Runs per second.
    pub processed_hz: f32,

    /// Frames replaced before a run could read them, since the model was loaded.
    pub dropped: u64,

    /// The share of eye frames whose gaze the quality gate dropped, 0 to 1. `None`
    /// when no frame in the window went through a gate (models without one).
    pub gaze_refused: Option<f32>,

    /// The share of face frames the cheek puff model ran on too, 0 to 1. `None`
    /// without that model.
    pub cheek_runs: Option<f32>,
}

/// One processed run.
#[derive(Debug, Clone, Copy)]
struct Sample {
    at: Instant,
    prepare: Duration,
    run: Duration,
    adapter: Duration,
    frame_age: Duration,
}

/// Collects a slot's timings.
#[derive(Debug, Clone, Default)]
pub struct StatsWindow {
    samples: VecDeque<Sample>,
    inputs: VecDeque<Instant>,
    dropped: u64,

    /// Each gated frame and whether its gaze was dropped.
    gates: VecDeque<(Instant, bool)>,

    /// Each face frame with a cheek puff model, and whether that model ran.
    cheeks: VecDeque<(Instant, bool)>,
}

/// The share of marked frames, or `None` without any frame.
fn share(frames: &VecDeque<(Instant, bool)>) -> Option<f32> {
    if frames.is_empty() {
        return None;
    }

    let marked = frames.iter().filter(|(_, marked)| *marked).count();

    Some(marked as f32 / frames.len() as f32)
}

impl StatsWindow {
    /// Counts a new frame. `skipped` says how many came before it unread.
    pub fn record_input(&mut self, at: Instant, skipped: u64) {
        self.inputs.push_back(at);
        self.dropped += skipped;
        self.trim(at);
    }

    /// Counts a frame that went through the quality gate.
    pub fn record_gate(&mut self, at: Instant, refused: bool) {
        self.gates.push_back((at, refused));
        self.trim(at);
    }

    /// Counts a face frame, and whether the cheek puff model ran on it.
    pub fn record_cheek(&mut self, at: Instant, ran: bool) {
        self.cheeks.push_back((at, ran));
        self.trim(at);
    }

    /// Adds a processed run.
    pub fn record_run(
        &mut self,
        at: Instant,
        prepare: Duration,
        run: Duration,
        adapter: Duration,
        frame_age: Duration,
    ) {
        self.samples.push_back(Sample {
            at,
            prepare,
            run,
            adapter,
            frame_age,
        });
        self.trim(at);
    }

    /// Forgets what's past the window.
    fn trim(&mut self, now: Instant) {
        let old = |at: Instant| now.saturating_duration_since(at) > WINDOW;

        while self.samples.front().is_some_and(|sample| old(sample.at)) {
            self.samples.pop_front();
        }
        while self.inputs.front().is_some_and(|at| old(*at)) {
            self.inputs.pop_front();
        }
        while self.gates.front().is_some_and(|(at, _)| old(*at)) {
            self.gates.pop_front();
        }
        while self.cheeks.front().is_some_and(|(at, _)| old(*at)) {
            self.cheeks.pop_front();
        }
    }

    /// The figures at time `now`.
    pub fn snapshot(&mut self, now: Instant) -> SlotStats {
        self.trim(now);

        let stage = |read: fn(&Sample) -> Duration| {
            let mut values: Vec<f32> = self
                .samples
                .iter()
                .map(|sample| read(sample).as_secs_f32() * 1000.0)
                .collect();

            let Some(last) = values.len().checked_sub(1) else {
                return StageStats::default();
            };
            values.sort_by(f32::total_cmp);

            StageStats {
                mean_ms: values.iter().sum::<f32>() / values.len() as f32,
                p95_ms: values[last * 95 / 100],
            }
        };

        let per_second = |count: usize| count as f32 / WINDOW.as_secs_f32();

        SlotStats {
            prepare: stage(|sample| sample.prepare),
            run: stage(|sample| sample.run),
            adapter: stage(|sample| sample.adapter),
            frame_age: stage(|sample| sample.frame_age),
            input_hz: per_second(self.inputs.len()),
            processed_hz: per_second(self.samples.len()),
            dropped: self.dropped,
            gaze_refused: share(&self.gates),
            cheek_runs: share(&self.cheeks),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    // Figures come from the runs in the window, and older ones fall out.
    #[test]
    fn snapshot_covers_only_the_window() {
        let start = Instant::now();
        let mut stats = StatsWindow::default();

        stats.record_run(start, MS, 100 * MS, MS, MS);
        for k in 0..4 {
            stats.record_run(start + WINDOW + 2 * MS + k * MS, MS, 4 * MS, MS, MS);
        }

        let snapshot = stats.snapshot(start + WINDOW + 10 * MS);

        assert!((snapshot.run.mean_ms - 4.0).abs() < 1e-3);
        assert_eq!(snapshot.processed_hz, 2.0);
    }

    // Skipped frames add up, and the rate counts only what's in the window.
    #[test]
    fn inputs_count_rate_and_drops() {
        let start = Instant::now();
        let mut stats = StatsWindow::default();

        stats.record_input(start, 0);
        stats.record_input(start, 3);

        let snapshot = stats.snapshot(start);

        assert_eq!(snapshot.dropped, 3);
        assert_eq!(snapshot.input_hz, 1.0);
    }

    // The refused share counts gated frames only, and is absent without any.
    #[test]
    fn gate_share_counts_gated_frames() {
        let start = Instant::now();
        let mut stats = StatsWindow::default();

        assert_eq!(stats.snapshot(start).gaze_refused, None);

        stats.record_gate(start, true);
        for _ in 0..3 {
            stats.record_gate(start, false);
        }

        assert_eq!(stats.snapshot(start).gaze_refused, Some(0.25));
    }

    // The cheek model's share counts face frames, and is absent without that model.
    #[test]
    fn cheek_share_counts_face_frames() {
        let start = Instant::now();
        let mut stats = StatsWindow::default();

        assert_eq!(stats.snapshot(start).cheek_runs, None);

        stats.record_cheek(start, true);
        stats.record_cheek(start, false);

        assert_eq!(stats.snapshot(start).cheek_runs, Some(0.5));
        assert_eq!(stats.snapshot(start).gaze_refused, None);
    }

    // With nothing recorded the figures are zero, without dividing by zero.
    #[test]
    fn empty_stats_are_zero() {
        assert_eq!(
            StatsWindow::default().snapshot(Instant::now()),
            SlotStats::default()
        );
    }
}
