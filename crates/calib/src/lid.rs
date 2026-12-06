//! An eyelid's open level that follows where the eye looks.
//!
//! The upper lid rides on the eye: it drops when the eye looks down and lifts when it
//! looks up. With one fixed open level, a look down with the eye wide open reads as
//! half closed. So the open level straight ahead is scaled by a small polynomial in
//! the eye's gaze `g` (see [`model_gaze`]):
//!
//! `open(g) = open · (1 + up·gy⁺ + down·gy⁻ + up_squared·gy² + side·gx)`
//!
//! with `gy⁺ = max(gy, 0)` and `gy⁻ = min(gy, 0)`: the lid drops about twice as fast
//! looking down as it rises looking up (LEAP, 2026-12-06), so each half has its own
//! slope. Below the lowest gaze the fit saw (`down_reach`) the factor stays flat: a
//! relaxed lid barely drops further there while the gaze reading keeps going, so
//! stretching the slope would read a relaxed eye as wide.
//!
//! The coefficients are learned from open-eye samples of a gaze look-around or a VR
//! dot calibration. The limits and thresholds here are estimates until they are
//! tuned on recordings.

use serde::{Deserialize, Serialize};

use crate::layout::Domain;
use crate::params::AxisParams;

/// Largest size of the gaze the model reads. Past the calibrated range the lid hides
/// the pupil, so the gaze there means little and the model isn't stretched further.
pub const GAZE_LIMIT: f32 = 1.5;

/// The largest size of each coefficient.
const LIMITS: LidByGaze = LidByGaze {
    up: 0.6,
    down: Some(0.8),
    up_squared: 0.6,
    side: 0.3,
    down_reach: None,
};

/// Width of the vertical gaze bins the fit balances: each bin weighs as much as any
/// other, so the few samples looking down aren't drowned by the many straight ahead.
const BALANCE_BIN: f32 = 0.25;

/// The most a sample can weigh after the balance, so a stray sample alone in a far
/// bin doesn't steer the fit.
const MAX_WEIGHT: f64 = 5.0;

/// The share of open samples that may lie below the fit's `down_reach`.
const DOWN_REACH_SHARE: f32 = 0.02;

/// The open level never shrinks or grows past these shares of the level straight ahead.
const FACTOR_RANGE: (f32, f32) = (0.3, 2.0);

/// The closed-to-open span at a gaze is never taken as less than this share of the
/// span straight ahead. Where the open level drops to the closed one (a bad range, or
/// a strong down correction) the rescale would blow up and flip the lid to closed.
/// LEAP looking at the lowest dot measured about 0.46 (closed is about 0.4 of open),
/// so the floor sits below that.
const MIN_SPAN_SHARE: f32 = 0.3;

/// A sample whose lid is below this share of the median counts as a blink and is
/// left out of the fit.
pub const BLINK_SHARE: f32 = 0.6;

/// Fewest open-eye samples a fit needs.
pub const MIN_FIT_SAMPLES: usize = 30;

/// How strongly the fit pulls the coefficients toward 0, per sample. It keeps a
/// look-around that barely moved vertically from inventing a strong slope. At 0.02
/// it shrank a slope fitted over ±1 by about a tenth; at this level it only bites on a
/// gaze that moved a few hundredths.
const RIDGE: f64 = 0.001;

/// How the open level of one eye changes with its gaze, as shares of the open level
/// straight ahead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LidByGaze {
    /// Per unit of upward gaze.
    pub up: f32,

    /// Per unit of downward gaze (a positive value lowers the lid looking down).
    /// `None` in a model saved before the split: the up slope serves both halves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down: Option<f32>,

    /// Per unit of squared vertical gaze.
    pub up_squared: f32,

    /// Per unit of gaze to the right.
    pub side: f32,

    /// The lowest vertical gaze the factor follows; below it the factor stays as it is
    /// there. `None` (an old model) follows the gaze all the way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down_reach: Option<f32>,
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
            down: self
                .down
                .map(|down| bound(down, LIMITS.down.unwrap_or(LIMITS.up))),
            up_squared: bound(self.up_squared, LIMITS.up_squared),
            side: bound(self.side, LIMITS.side),
            down_reach: self
                .down_reach
                .filter(|reach| reach.is_finite())
                .map(|reach| reach.clamp(-GAZE_LIMIT, 0.0)),
        }
    }

    /// The open level at `gaze` (x, y on ±1), as a share of the level straight ahead.
    pub fn factor(&self, gaze: [f32; 2]) -> f32 {
        let [x, y] = gaze.map(|value| if value.is_finite() { value } else { 0.0 });
        let y = self.down_reach.map_or(y, |reach| y.max(reach));
        let vertical = if y >= 0.0 {
            self.up * y
        } else {
            self.down.unwrap_or(self.up) * y
        };
        let factor = 1.0 + vertical + self.up_squared * y * y + self.side * x;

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

    // Each vertical bin weighs the same in all; the weights add up to the sample count,
    // so the ridge keeps its strength.
    let bin = |y: f32| (y / BALANCE_BIN).floor() as i32;
    let mut counts = std::collections::HashMap::new();
    for (_, [_, y]) in &open {
        *counts.entry(bin(*y)).or_insert(0usize) += 1;
    }
    let per_bin = open.len() as f64 / counts.len() as f64;
    let weight_of = |y: f32| (per_bin / counts[&bin(y)] as f64).min(MAX_WEIGHT);

    // Least squares on lid = c0 + c1·y⁺ + c2·y⁻ + c3·x, with a ridge on c1..c3. The two
    // slopes already bend at the middle; a y² term on top would only trade off against
    // them, so a new fit has none (an old model keeps its own).
    let mut normal = [[0.0f64; 4]; 4];
    let mut target = [0.0f64; 4];

    for &(lid, [x, y]) in &open {
        let weight = weight_of(y);
        let row = [
            1.0,
            f64::from(y.max(0.0)),
            f64::from(y.min(0.0)),
            f64::from(x),
        ];

        for i in 0..4 {
            for j in 0..4 {
                normal[i][j] += weight * row[i] * row[j];
            }
            target[i] += weight * row[i] * f64::from(lid);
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

    // The factor follows the gaze only as far down as the samples went.
    let mut ys: Vec<f32> = open.iter().map(|(_, [_, y])| *y).collect();
    ys.sort_by(f32::total_cmp);
    let reach = ys[((ys.len() as f32 * DOWN_REACH_SHARE) as usize).min(ys.len() - 1)];

    Some(
        LidByGaze {
            up: (c[1] / c[0]) as f32,
            down: Some((c[2] / c[0]) as f32),
            up_squared: 0.0,
            side: (c[3] / c[0]) as f32,
            down_reach: Some(reach.min(0.0)),
        }
        .normalized(),
    )
}

/// Solves `a · x = b` by Gaussian elimination with partial pivoting.
pub(crate) fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;

        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);

        for row in col + 1..N {
            let scale = a[row][col] / a[col][col];

            for k in col..N {
                a[row][k] -= scale * a[col][k];
            }
            b[row] -= scale * b[col];
        }
    }

    let mut x = [0.0; N];
    for row in (0..N).rev() {
        let rest: f64 = (row + 1..N).map(|k| a[row][k] * x[k]).sum();

        x[row] = (b[row] - rest) / a[row][row];
    }

    x.iter().all(|value| value.is_finite()).then_some(x)
}
