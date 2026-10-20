//! Smoothing with a short look-ahead.

use super::{AxisFilter, OneEuro};

/// A [`OneEuro`] whose output is pushed ahead along the current velocity, to
/// hide the lag the smoothing adds.
#[derive(Debug)]
pub struct Predict {
    inner: OneEuro,

    /// How far ahead to extrapolate, in seconds.
    lead_sec: f32,

    /// Largest extrapolated offset, in domain units.
    max_step: f32,
}

impl Predict {
    /// Wraps `inner`; `lead_ms` is the look-ahead and `max_step` caps the
    /// offset so a noisy velocity cannot throw the output far off.
    pub fn new(inner: OneEuro, lead_ms: f32, max_step: f32) -> Self {
        Self {
            inner,
            lead_sec: lead_ms / 1000.0,
            max_step: max_step.max(0.0),
        }
    }
}

impl AxisFilter for Predict {
    fn ingest(&mut self, x: f32, t: f64) {
        self.inner.ingest(x, t);
    }

    fn output(&mut self, t: f64) -> f32 {
        let smoothed = self.inner.output(t);
        let lead = self.inner.velocity(t) * self.lead_sec;

        smoothed + lead.clamp(-self.max_step, self.max_step)
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}
