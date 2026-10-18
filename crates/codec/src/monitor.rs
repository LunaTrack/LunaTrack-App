//! Sustained-loss detection with injected time.

use std::collections::VecDeque;

/// Number of camera streams the monitor tracks.
const STREAMS: usize = 3;

/// Thresholds for requesting a capture restart.
#[derive(Clone, Copy, Debug)]
pub struct LossPolicy {
    /// Length of the sliding window over which decoded and discarded frames
    /// are counted, in milliseconds.
    pub window_ms: u64,

    /// Restart when the discarded fraction of the window exceeds this.
    pub max_discard_ratio: f32,

    /// The ratio is not judged while the window holds fewer frames than this.
    pub min_frames: u32,

    /// Restart when a stream decodes no frame for this long, in milliseconds.
    pub stall_ms: u64,
}

impl Default for LossPolicy {
    fn default() -> Self {
        Self {
            window_ms: 2000,
            max_discard_ratio: 0.30,
            min_frames: 4,
            stall_ms: 1000,
        }
    }
}

/// Why the monitor asks for a capture restart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RestartReason {
    /// Too many frames were discarded inside the window.
    LossRate {
        /// Offending stream.
        stream: u8,

        /// Frames discarded inside the window.
        discarded: u32,

        /// Frames decoded or discarded inside the window.
        total: u32,
    },

    /// A stream produced no decoded frame for the stall interval.
    Stall {
        /// Offending stream.
        stream: u8,

        /// How long the stream has been silent, in milliseconds.
        since_ms: u64,
    },
}

/// Per-stream bookkeeping.
#[derive(Debug, Default)]
struct StreamState {
    /// Outcomes inside the window as (time, discarded), oldest first.
    events: VecDeque<(u64, bool)>,

    /// Time of the last decoded frame, or of the epoch start.
    last_progress_ms: u64,
}

impl StreamState {
    /// Returns (total, discarded) counts of the stored events.
    fn counts(&self) -> (u32, u32) {
        let total = self.events.len() as u32;
        let discarded = self.events.iter().filter(|event| event.1).count() as u32;

        (total, discarded)
    }
}

/// Watches decode outcomes of the three streams and decides when to restart.
///
/// Pure: the caller supplies timestamps (milliseconds from any monotonic
/// origin) and acts on the returned [`RestartReason`].
#[derive(Debug)]
pub struct LossMonitor {
    policy: LossPolicy,
    running: bool,
    streams: [StreamState; STREAMS],
}

impl LossMonitor {
    /// Creates a stopped monitor; call [`start`](Self::start) to arm it.
    pub fn new(policy: LossPolicy) -> Self {
        Self {
            policy,
            running: false,
            streams: Default::default(),
        }
    }

    /// An epoch started at `now_ms`: clears history and starts every stall clock.
    pub fn start(&mut self, now_ms: u64) {
        self.running = true;

        for stream in &mut self.streams {
            stream.events.clear();
            stream.last_progress_ms = now_ms;
        }
    }

    /// Capture is not running: no restart is requested until the next `start`.
    pub fn stop(&mut self) {
        self.running = false;
    }

    /// Records a decoded frame. Out-of-range streams are ignored.
    pub fn frame_decoded(&mut self, stream: u8, now_ms: u64) {
        let window_ms = self.policy.window_ms;

        if let Some(state) = self.streams.get_mut(usize::from(stream)) {
            state.events.push_back((now_ms, false));
            state.last_progress_ms = now_ms;
            prune(&mut state.events, now_ms, window_ms);
        }
    }

    /// Records a discarded frame. Out-of-range streams are ignored.
    pub fn frame_discarded(&mut self, stream: u8, now_ms: u64) {
        let window_ms = self.policy.window_ms;

        if let Some(state) = self.streams.get_mut(usize::from(stream)) {
            state.events.push_back((now_ms, true));
            prune(&mut state.events, now_ms, window_ms);
        }
    }

    /// Returns the first stream that violates the policy at `now_ms`.
    pub fn check(&mut self, now_ms: u64) -> Option<RestartReason> {
        if !self.running {
            return None;
        }

        for (index, state) in self.streams.iter_mut().enumerate() {
            let stream = index as u8;
            prune(&mut state.events, now_ms, self.policy.window_ms);

            // Loss rate: only judged once the window holds enough frames.
            let (total, discarded) = state.counts();

            if total >= self.policy.min_frames.max(1)
                && discarded as f32 / total as f32 > self.policy.max_discard_ratio
            {
                return Some(RestartReason::LossRate {
                    stream,
                    discarded,
                    total,
                });
            }

            // Stall: no decoded frame since the last one (or the epoch start).
            let silent_ms = now_ms.saturating_sub(state.last_progress_ms);

            if silent_ms >= self.policy.stall_ms {
                return Some(RestartReason::Stall {
                    stream,
                    since_ms: silent_ms,
                });
            }
        }

        None
    }

    /// Returns (decoded, discarded) counts inside the current window.
    ///
    /// The window is advanced by the recording calls and by `check`. An
    /// out-of-range stream reports (0, 0).
    pub fn window_counts(&self, stream: u8) -> (u32, u32) {
        let Some(state) = self.streams.get(usize::from(stream)) else {
            return (0, 0);
        };

        let (total, discarded) = state.counts();

        (total - discarded, discarded)
    }
}

/// Drops events older than the window.
fn prune(events: &mut VecDeque<(u64, bool)>, now_ms: u64, window_ms: u64) {
    while let Some(&(time, _)) = events.front() {
        if now_ms.saturating_sub(time) > window_ms {
            events.pop_front();
        } else {
            break;
        }
    }
}
