//! The eye post stage: it runs after the left/right blend and works on the gaze
//! and lid values the calibration produced, so the calibration page and OSC see
//! the same numbers.
//!
//! It does three things, in order: it lets the open eye stand in for a closed one,
//! combines the two gazes by the gaze mode, and limits how far the eyes diverge.
//!
//! Gaze is indexed `[side][axis]`: side 0 is left and 1 is right, axis 0 is x and 1
//! is y. +x is the user's right.

use crate::params::{DivergenceClamp, EyeSettings, EyeSide, GazeMode};

/// Openness at or below which an eye counts as closed. NEXT's closed lid reads near
/// zero, so anything under this is clearly shut.
pub const LID_CLOSED: f32 = 0.2;

/// Openness at or above which an eye counts as open. Only a clearly open lid teaches
/// the offset, so a half-shut eye doesn't skew it.
pub const LID_OPEN: f32 = 0.5;

/// Time constant of the learned offset, in seconds. Short enough to follow a change
/// in pose, long enough that one noisy frame barely moves it.
pub const OFFSET_TAU_SEC: f64 = 0.3;

/// A smooth step from 0 at `e0` to 1 at `e1`, flat outside both. It has no kink at
/// either edge, so a lid fades in without a jump. `e1` must be above `e0`.
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }

    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}

/// Positions of the stage's inputs in the engine's outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EyeSlots {
    /// Gaze output index per side and axis.
    pub gaze: [[usize; 2]; 2],

    /// Openness output index per side.
    pub lid: [usize; 2],
}

/// One tick's inputs to the stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyeFrame {
    /// Gaze per side and axis, after the calibration.
    pub gaze: [[f32; 2]; 2],

    /// Openness per side. An inactive lid is passed as fully open.
    pub lid: [f32; 2],

    /// Output bounds per side and axis, applied to the results.
    pub clamp: [[[f32; 2]; 2]; 2],

    /// Whether both gaze sides are provided right now.
    pub active: bool,
}

/// What the stage keeps between ticks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EyeStage {
    /// Learned right minus left gaze, per axis. `None` until both eyes have been open
    /// once since the last reset.
    offset: Option<[f32; 2]>,

    /// The last gaze the stage output. It is held while both eyes are shut.
    held: Option<[[f32; 2]; 2]>,
}

impl EyeStage {
    /// Forgets the offset and the held gaze.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Runs the stage for one tick that came `dt` seconds after the last one.
    pub fn apply(&mut self, dt: f64, settings: &EyeSettings, frame: &EyeFrame) -> [[f32; 2]; 2] {
        // Without both gazes there is nothing to blend, and a held gaze would be stale.
        if !frame.active {
            self.held = None;

            return frame.gaze;
        }

        let [lid_l, lid_r] = frame.lid;
        let both_closed = lid_l < LID_CLOSED && lid_r < LID_CLOSED;

        // Both shut: keep looking where the eyes last were, as NEXT is trained for blinks.
        if both_closed && let Some(held) = self.held {
            return held;
        }

        if lid_l >= LID_OPEN && lid_r >= LID_OPEN {
            self.learn_offset(dt, frame.gaze);
        }

        let mut gaze = frame.gaze;
        let offset = self.offset.unwrap_or([0.0; 2]);

        // With both shut there is no open eye to follow, so the gaze passes through.
        if !both_closed {
            let closed = [closed_amount(lid_l), closed_amount(lid_r)];

            if lid_l < lid_r {
                // The left eye is less open, so it moves toward the right eye's gaze.
                let target = [frame.gaze[1][0] - offset[0], frame.gaze[1][1] - offset[1]];

                gaze[0] = lerp2(frame.gaze[0], target, closed[0]);
            } else if lid_r < lid_l {
                let target = [frame.gaze[0][0] + offset[0], frame.gaze[0][1] + offset[1]];

                gaze[1] = lerp2(frame.gaze[1], target, closed[1]);
            }
        }

        match settings.gaze_mode {
            GazeMode::Independent => {}
            GazeMode::Fused => {
                let mean = [
                    (gaze[0][0] + gaze[1][0]) / 2.0,
                    (gaze[0][1] + gaze[1][1]) / 2.0,
                ];

                gaze = [mean, mean];
            }
            GazeMode::Dominant => {
                let source = match settings.dominant_eye {
                    EyeSide::Left => gaze[0],
                    EyeSide::Right => gaze[1],
                };

                gaze = [source, source];
            }
        }

        // The limits only make sense when the eyes are free to differ.
        if settings.gaze_mode == GazeMode::Independent && settings.divergence_clamp.enabled {
            limit_divergence(&mut gaze, &settings.divergence_clamp);
        }

        for (values, bounds) in gaze.iter_mut().zip(frame.clamp) {
            for (value, [lo, hi]) in values.iter_mut().zip(bounds) {
                // Written as max/min so a bad range can't panic.
                *value = value.max(lo).min(hi);
            }
        }

        self.held = Some(gaze);

        gaze
    }

    /// Moves the learned offset toward the current right-minus-left gaze.
    fn learn_offset(&mut self, dt: f64, gaze: [[f32; 2]; 2]) {
        let target = [gaze[1][0] - gaze[0][0], gaze[1][1] - gaze[0][1]];

        // The first sample is taken as it is, so the offset doesn't start from zero.
        let Some(current) = self.offset else {
            self.offset = Some(target);

            return;
        };

        let alpha = (1.0 - (-dt / OFFSET_TAU_SEC).exp()) as f32;

        self.offset = Some([
            lerp(current[0], target[0], alpha),
            lerp(current[1], target[1], alpha),
        ]);
    }
}

/// How closed an eye is, from 0 when open to 1 when shut.
fn closed_amount(lid: f32) -> f32 {
    1.0 - smoothstep(LID_CLOSED, LID_OPEN, lid)
}

/// Linear interpolation from `a` to `b` by `t`.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Per-axis linear interpolation of two points.
fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t)]
}

/// Limits how far the eyes point away from or toward each other.
///
/// Turning outward puts the right eye's x above the left eye's. This assumes the
/// per-eye flip settings upstream already gave the eyes that sign convention.
fn limit_divergence(gaze: &mut [[f32; 2]; 2], clamp: &DivergenceClamp) {
    let [left, right] = gaze;

    // Outward turning is never wanted, so both eyes go to their mean.
    if right[0] - left[0] > 0.0 {
        let mean = (left[0] + right[0]) / 2.0;

        left[0] = mean;
        right[0] = mean;
    } else {
        // Converging is allowed up to the limit.
        pull_to_gap(&mut left[0], &mut right[0], clamp.max_converge_x);
    }

    pull_to_gap(&mut left[1], &mut right[1], clamp.max_gap_y);
}

/// Pulls two values toward their mean until they differ by at most `max`. The mean
/// stays where it is, and the order of the two is kept.
fn pull_to_gap(a: &mut f32, b: &mut f32, max: f32) {
    let gap = *a - *b;

    if gap.abs() <= max {
        return;
    }

    let mean = (*a + *b) / 2.0;
    let half = gap.signum() * max / 2.0;

    *a = mean + half;
    *b = mean - half;
}
