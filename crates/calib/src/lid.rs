//! An eyelid's open level that follows where the eye looks.
//!
//! The upper lid rides on the eye: it drops when the eye looks down and lifts when it
//! looks up. With one fixed open level, a look down with the eye wide open reads as
//! half closed. So the open level straight ahead is scaled by a small polynomial in
//! the eye's gaze `g` (see [`model_gaze`]):
//!
//! `open(g) = open · (1 + up·gy + up_squared·gy² + side·gx)`
//!
//! The coefficients are learned from open-eye samples of a gaze look-around. The
//! limits and thresholds here are estimates until they are tuned on recordings.

use serde::{Deserialize, Serialize};

use crate::layout::Domain;
use crate::params::AxisParams;

/// Largest size of the gaze the model reads. Past the calibrated range the lid hides
/// the pupil, so the gaze there means little and the model isn't stretched further.
pub const GAZE_LIMIT: f32 = 1.5;

/// The largest size of each coefficient.
const LIMITS: LidByGaze = LidByGaze {
    up: 0.6,
    up_squared: 0.6,
    side: 0.3,
};

/// The open level never shrinks or grows past these shares of the level straight ahead.
const FACTOR_RANGE: (f32, f32) = (0.3, 2.0);

/// The closed-to-open span at a gaze is never taken as less than this share of the
/// span straight ahead. Where the open level drops to the closed one (a bad range, or
/// a strong down correction) the rescale would blow up and flip the lid to closed.
const MIN_SPAN_SHARE: f32 = 0.5;

/// A sample whose lid is below this share of the median counts as a blink and is
/// left out of the fit.
pub const BLINK_SHARE: f32 = 0.6;

/// Fewest open-eye samples a fit needs.
pub const MIN_FIT_SAMPLES: usize = 30;

/// How strongly the fit pulls the coefficients toward 0, per sample. It keeps a
/// look-around that barely moved vertically from inventing a strong slope.
const RIDGE: f64 = 0.02;

/// How the open level of one eye changes with its gaze, as shares of the open level
/// straight ahead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LidByGaze {
    /// Per unit of upward gaze.
    pub up: f32,

    /// Per unit of squared vertical gaze.
    pub up_squared: f32,

    /// Per unit of gaze to the right.
    pub side: f32,
}

impl LidByGaze {
    /// The coefficients forced into their limits; a NaN becomes 0.
    pub fn normalized(self) -> Self {
        let bound = |value: f32, limit: f32| {
            if value.is_finite() {
                value.clamp(-limit, limit)
            } else {
                0.0
            }
        };

        Self {
            up: bound(self.up, LIMITS.up),
            up_squared: bound(self.up_squared, LIMITS.up_squared),
            side: bound(self.side, LIMITS.side),
        }
    }

    /// The open level at `gaze` (x, y on ±1), as a share of the level straight ahead.
    pub fn factor(&self, gaze: [f32; 2]) -> f32 {
        let [x, y] = gaze.map(|value| if value.is_finite() { value } else { 0.0 });
        let factor = 1.0 + self.up * y + self.up_squared * y * y + self.side * x;

        factor.clamp(FACTOR_RANGE.0, FACTOR_RANGE.1)
    }
}

/// The gaze the model reads on one axis: the corrected gaze `corrected` after the
/// center and the Simple-mode range of `params`, but before any curve and clamp.
///
/// A Graph curve flattens at its ends, so its output stops moving while the eye, and
/// the lid with it, keeps turning. On ±1 over the calibrated range, then straight on
/// up to [`GAZE_LIMIT`].
pub fn model_gaze(params: &AxisParams, corrected: f32) -> f32 {
    let gaze = params.map_simple(Domain::Signed, corrected - params.center);

    if gaze.is_finite() {
        gaze.clamp(-GAZE_LIMIT, GAZE_LIMIT)
    } else {
        0.0
    }
}

/// Moves raw lid value `raw` so that the closed-to-open span at this gaze lands on the
/// span straight ahead, `range` (closed, open). `factor` is the open level here, as a
/// share of the one straight ahead.
pub fn rescale(raw: f32, range: [f32; 2], factor: f32) -> f32 {
    let [closed, open] = range;
    let span = open - closed;

    // A degenerate range has nothing to stretch.
    if span.is_nan() || span.abs() < 1e-6 {
        return raw;
    }

    // Kept on the span's side, and at least the floor's share of it.
    let here = (open * factor - closed) / span;
    let here = if here.is_finite() {
        here.max(MIN_SPAN_SHARE)
    } else {
        1.0
    };

    closed + (raw - closed) / here
}

/// Fits the coefficients to samples of (raw lid, mapped gaze) taken with the eye open.
///
/// Blinks are dropped first. Returns `None` with too few samples or a fit that doesn't
/// make sense, such as an open level at or below 0.
pub fn fit(samples: &[(f32, [f32; 2])]) -> Option<LidByGaze> {
    let finite: Vec<(f32, [f32; 2])> = samples
        .iter()
        .copied()
        .filter(|(lid, gaze)| lid.is_finite() && gaze.iter().all(|value| value.is_finite()))
        .collect();

    let mut lids: Vec<f32> = finite.iter().map(|(lid, _)| *lid).collect();
    lids.sort_by(f32::total_cmp);
    let median = *lids.get(lids.len() / 2)?;

    let open: Vec<(f32, [f32; 2])> = finite
        .into_iter()
        .filter(|(lid, _)| *lid >= BLINK_SHARE * median)
        .collect();

    if open.len() < MIN_FIT_SAMPLES {
        return None;
    }

    // Least squares on lid = c0 + c1·y + c2·y² + c3·x, with a ridge on c1..c3.
    let mut normal = [[0.0f64; 4]; 4];
    let mut target = [0.0f64; 4];

    for &(lid, [x, y]) in &open {
        let row = [1.0, f64::from(y), f64::from(y * y), f64::from(x)];

        for i in 0..4 {
            for j in 0..4 {
                normal[i][j] += row[i] * row[j];
            }
            target[i] += row[i] * f64::from(lid);
        }
    }

    let ridge = RIDGE * open.len() as f64;
    for (i, row) in normal.iter_mut().enumerate().skip(1) {
        row[i] += ridge;
    }

    let c = solve(normal, target)?;
    if c[0] <= 1e-6 {
        return None;
    }

    Some(
        LidByGaze {
            up: (c[1] / c[0]) as f32,
            up_squared: (c[2] / c[0]) as f32,
            side: (c[3] / c[0]) as f32,
        }
        .normalized(),
    )
}

/// Solves `a · x = b` by Gaussian elimination with partial pivoting.
pub(crate) fn solve(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    for col in 0..4 {
        let pivot = (col..4).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;

        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);

        for row in col + 1..4 {
            let scale = a[row][col] / a[col][col];

            for k in col..4 {
                a[row][k] -= scale * a[col][k];
            }
            b[row] -= scale * b[col];
        }
    }

    let mut x = [0.0; 4];
    for row in (0..4).rev() {
        let rest: f64 = (row + 1..4).map(|k| a[row][k] * x[k]).sum();

        x[row] = (b[row] - rest) / a[row][row];
    }

    x.iter().all(|value| value.is_finite()).then_some(x)
}
