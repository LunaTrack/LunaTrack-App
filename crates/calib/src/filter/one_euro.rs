//! One Euro filter (Casiez et al. 2012) with separate input and evaluation.

use std::f32::consts::TAU;

use super::AxisFilter;

/// Input older than this no longer counts as moving (seconds).
const VELOCITY_FADE_START: f64 = 0.1;

/// Input this old counts as standing still (seconds).
const VELOCITY_FADE_END: f64 = 0.3;

/// Smoothing factor of a first order low-pass with `cutoff` Hz over `dt`.
fn alpha(cutoff: f32, dt: f32) -> f32 {
    let tau = 1.0 / (TAU * cutoff);

    1.0 / (1.0 + tau / dt)
}

/// A One Euro filter that can be evaluated more often than it is fed.
///
/// Classic implementations move their state only when a sample arrives, so
/// evaluating faster than the input gives a step pattern. Here `ingest` only
/// records the sample and the speed, and `output` advances the state by the
/// real time since the previous evaluation toward the held sample.
#[derive(Debug)]
pub struct OneEuro {
    min_cutoff: f32,
    beta: f32,
    d_cutoff: f32,

    /// Smoothed value at `last_eval`.
    value: f32,

    /// Low-passed speed measured between consecutive input samples.
    speed: f32,

    /// The newest input sample.
    input: Option<(f32, f64)>,

    /// Time the state was last advanced to.
    last_eval: f64,
}

impl OneEuro {
    /// A filter with the given cutoffs (Hz) and speed coefficient.
    pub fn new(min_cutoff: f32, beta: f32, d_cutoff: f32) -> Self {
        Self {
            min_cutoff,
            beta,
            d_cutoff,
            value: 0.0,
            speed: 0.0,
            input: None,
            last_eval: 0.0,
        }
    }

    /// The filtered speed (domain units per second) as of `t`.
    ///
    /// It fades to zero when the input stalls, so a lead derived from it does
    /// not keep running ahead of a source that stopped.
    pub fn velocity(&self, t: f64) -> f32 {
        let Some((_, t_in)) = self.input else {
            return 0.0;
        };

        let age = t - t_in;
        let weight =
            ((VELOCITY_FADE_END - age) / (VELOCITY_FADE_END - VELOCITY_FADE_START)).clamp(0.0, 1.0);

        self.speed * weight as f32
    }
}

impl AxisFilter for OneEuro {
    fn ingest(&mut self, x: f32, t: f64) {
        let Some((prev_x, prev_t)) = self.input else {
            // The first sample starts the filter on the input, with no jump.
            self.value = x;
            self.speed = 0.0;
            self.last_eval = t;
            self.input = Some((x, t));

            return;
        };

        // Speed comes from the input samples only, never from repeated
        // holds, so it stays right when evaluations outnumber inputs.
        let dt = t - prev_t;
        if dt > 0.0 {
            let raw_speed = (x - prev_x) / dt as f32;

            self.speed += alpha(self.d_cutoff, dt as f32) * (raw_speed - self.speed);
        }

        self.input = Some((x, t));
    }

    fn output(&mut self, t: f64) -> f32 {
        let Some((x, _)) = self.input else {
            return 0.0;
        };

        let dt = t - self.last_eval;
        if dt <= 0.0 {
            return self.value;
        }

        // Faster motion raises the cutoff so the filter lags less.
        let cutoff = self.min_cutoff + self.beta * self.velocity(t).abs();

        self.value += alpha(cutoff, dt as f32) * (x - self.value);
        self.last_eval = t;

        self.value
    }

    fn reset(&mut self) {
        self.value = 0.0;
        self.speed = 0.0;
        self.input = None;
        self.last_eval = 0.0;
    }
}
