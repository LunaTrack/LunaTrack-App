//! Feeds the calibration engine from the workers.
//!
//! Inference never runs here. `drain` only takes results that are ready, because it
//! runs on the engine's thread and must never block a tick.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use calib::{AxisKey, RawFrame, RawSource};

use crate::frames::{CameraRole, FrameSlots};
use crate::worker::{Published, SlotShared};

/// What the active mask was computed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MaskInputs {
    generations: [u64; 2],
    running: [bool; 2],
    fresh: [bool; 3],
}

/// The tracking source: results with their frames' times, and the axes with live data.
pub struct TrackingSource {
    /// The engine's clock starts here.
    zero: Instant,
    frames: Arc<FrameSlots>,
    slots: [Arc<SlotShared>; 2],
    results: Vec<Published>,
    mask: BTreeSet<AxisKey>,
    mask_inputs: Option<MaskInputs>,
}

impl TrackingSource {
    pub(crate) fn new(zero: Instant, frames: Arc<FrameSlots>, slots: [Arc<SlotShared>; 2]) -> Self {
        Self {
            zero,
            frames,
            slots,
            results: Vec::new(),
            mask: BTreeSet::new(),
            mask_inputs: None,
        }
    }

    /// Recomputes the mask if something it depends on changed. This runs 120 times a
    /// second, and almost always nothing has.
    fn update_mask(&mut self, now: Instant) {
        let provided = [self.slots[0].provided(), self.slots[1].provided()];
        let inputs = MaskInputs {
            generations: [self.slots[0].generation(), self.slots[1].generation()],
            running: [provided[0].is_some(), provided[1].is_some()],
            fresh: CameraRole::ALL.map(|role| self.frames.is_fresh(role, now)),
        };

        if self.mask_inputs == Some(inputs) {
            return;
        }

        self.mask_inputs = Some(inputs);
        self.mask = provided
            .iter()
            .flatten()
            .flat_map(|axes| axes.iter())
            .filter(|(_, role)| inputs.fresh[role.index()])
            .map(|(key, _)| key.clone())
            .collect();
    }
}

impl RawSource for TrackingSource {
    /// Unused: this source only hands over frames through [`Self::drain`].
    fn sample(&mut self, _t: f64) -> RawFrame {
        RawFrame::new()
    }

    fn drain(&mut self, _t: f64) -> Vec<(f64, RawFrame)> {
        self.update_mask(Instant::now());

        self.results.clear();
        for slot in &self.slots {
            slot.take_results(&mut self.results);
        }

        // Arrival times come from one monotonic clock and only newer frames are read,
        // so each axis's times only ever go up. They're off the poll's grid on purpose:
        // at 120 Hz polling a poll time would add up to 8 ms of error to a 17-40 ms
        // cadence, up to 47% noise in what a filter takes for its time step.
        let zero = self.zero;

        self.results
            .drain(..)
            .map(|result| {
                let time = result.arrived.saturating_duration_since(zero);

                (time.as_secs_f64(), result.frame)
            })
            .collect()
    }

    fn active(&self) -> Option<&BTreeSet<AxisKey>> {
        Some(&self.mask)
    }
}
