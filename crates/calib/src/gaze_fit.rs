//! The gaze correction a VR dot calibration learns.
//!
//! A camera that sees the eye from below and to the side doesn't give x and y
//! that each follow one direction: they mix, flip and bend. The dot calibration
//! shows targets at known angles and fits, per eye, two stages:
//!
//! - **Stage A**, a 2D correction of the raw gaze `(x, y)` toward the target
//!   angles: `u = a·x + b·y + c·x·y + d` per output axis, plus `x²`, `y²` and
//!   `x²·y` when there are enough dots, by least squares with a small ridge. It
//!   takes the mixing, the signs and the offset, and the second-order terms a
//!   gain that changes across the field and rows that bend, which the per-axis
//!   curves can't. Dots that don't fit (a look away, a blink the gate missed) are
//!   dropped one at a time.
//! - **Stage B**, a monotone curve per axis from the corrected value to the
//!   target, through one point per row or column of dots. It takes what bends.
//!   It is stored as the axis' graph curve, so the user can edit it.
//!
//! Targets are in output units: degrees over the gaze full scale. The limits
//! here are estimates until they are tuned on people.

use serde::{Deserialize, Serialize};

use crate::curve::Point;
use crate::lid;

/// Fewest dots a fit keeps; with fewer, the eye fails.
pub const MIN_FIT_DOTS: usize = 8;

/// A dot whose miss exceeds this (output units) and 2.5 times the fit's RMS miss
/// is dropped. At a 30° full scale this is 2°.
const OUTLIER_FLOOR: f32 = 2.0 / 30.0;

/// How many RMS misses make a dot an outlier.
const OUTLIER_RMS: f32 = 2.5;

/// How strongly the fit pulls each coefficient toward 0, per dot: almost nothing
/// for the linear terms, more for the cross term, which only a full grid pins down,
/// and a little for the second-order terms `x², y², x²·y`.
const RIDGE: [f64; 7] = [1e-4, 1e-4, 0.05, 0.0, 1e-3, 1e-3, 1e-3];

/// Fewest kept dots for the second-order terms; with fewer, stage A keeps its
/// four terms. Seven terms need a margin of dots over them, and the 13-dot grid's
/// three rows and columns to pin the squares down.
pub const MIN_SECOND_ORDER_DOTS: usize = 12;

/// Rounds of: the curves on the stage A so far, then the second-order stage A
/// fitted to where they need each dot. One round leaves part of a bend the first
/// curves had already taken; two settle it on a test grid and on real runs, and
/// more begin to fit the noise (leave-one-out grows).
const SECOND_ORDER_ROUNDS: usize = 2;

/// Targets this close (output units) belong to one row or column of dots.
const LEVEL_TOLERANCE: f32 = 0.03;

/// Curve points closer than this to the ends of the input range are dropped, so
/// the end points can be placed there.
const CURVE_EDGE: f32 = 0.98;

/// One dot as one eye saw it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DotSample {
    /// The median raw gaze while the dot was captured.
    pub raw: [f32; 2],

    /// Where the eye had to look, in output units.
    pub target: [f32; 2],
}

/// Stage A of one eye: corrected `u = c[0]·x + c[1]·y + c[2]·x·y + c[3]` per axis,
/// plus `q[0]·x² + q[1]·y² + q[2]·x²·y`, on the raw gaze moved by `mean` and
/// divided by `scale` first, which keeps the numbers in a range the fit handles
/// well.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GazeFit {
    pub mean: [f32; 2],
    pub scale: [f32; 2],
    pub x: [f32; 4],
    pub y: [f32; 4],

    /// The second-order terms (`x², y², x²·y`) of x and y; 0 in a four-term fit
    /// and in a fit saved before they existed.
    pub x2: [f32; 3],
    pub y2: [f32; 3],

    /// How far from `mean` the fit's dots reached, per axis, in `scale` units. The
    /// second-order terms see the gaze held inside it, so past the dots the
    /// correction goes on straight instead of curving away.
    pub reach: [f32; 2],

    /// The RMS miss of the dots kept, in degrees, after both stages.
    pub rms_deg: f32,

    /// How many dots the fit kept, and how many there were.
    pub dots_used: u32,
    pub dots_total: u32,
}

impl Default for GazeFit {
    /// The correction that changes nothing.
    fn default() -> Self {
        Self {
            mean: [0.0; 2],
            scale: [1.0; 2],
            x: [1.0, 0.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0, 0.0],
            x2: [0.0; 3],
            y2: [0.0; 3],
            reach: [0.0; 2],
            rms_deg: 0.0,
            dots_used: 0,
            dots_total: 0,
        }
    }
}

impl GazeFit {
    /// The corrected gaze of raw gaze `raw`.
    pub fn apply(&self, raw: [f32; 2]) -> [f32; 2] {
        let row = self.row(raw);
        let dot = |c: &[f32; 4], q: &[f32; 3]| {
            c.iter().chain(q).zip(row).map(|(c, v)| c * v).sum::<f32>()
        };

        [dot(&self.x, &self.x2), dot(&self.y, &self.y2)]
    }

    /// The terms of raw gaze `raw`: `x, y, x·y, 1`, then `x², y², x²·y` on the gaze
    /// held inside `reach`.
    fn row(&self, raw: [f32; 2]) -> [f32; 7] {
        let [x, y] = self.normalize(raw);
        // min and max rather than clamp, which panics on a reach that isn't one
        let [hx, hy] = [0, 1].map(|a| [x, y][a].max(-self.reach[a]).min(self.reach[a]));

        [x, y, x * y, 1.0, hx * hx, hy * hy, hx * hx * hy]
    }

    /// A file edited by hand can hold anything; a broken fit becomes no fit.
    pub fn normalized(self) -> Option<Self> {
        let finite = self
            .mean
            .iter()
            .chain(&self.scale)
            .chain(&self.x)
            .chain(&self.y)
            .chain(&self.x2)
            .chain(&self.y2)
            .chain(&self.reach)
            .all(|value| value.is_finite());
        let scaled = self.scale.iter().all(|&s| s.abs() > 1e-6);
        let reach = self.reach.iter().all(|&r| r >= 0.0);

        (finite && scaled && reach).then_some(self)
    }

    fn normalize(&self, raw: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|a| (raw[a] - self.mean[a]) / self.scale[a])
    }
}

/// How far one eye's gaze landed from check dots shown after a fit, through the
/// whole calibration (correction, center, map and clamp).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GazeCheck {
    /// The median and the largest miss over the dots, in degrees.
    pub median_deg: f32,
    pub max_deg: f32,

    /// Each dot's target and where the gaze landed, in output units.
    pub dots: Vec<CheckDot>,
}

impl Default for GazeCheck {
    fn default() -> Self {
        Self {
            median_deg: 0.0,
            max_deg: 0.0,
            dots: Vec::new(),
        }
    }
}

impl GazeCheck {
    /// A file edited by hand can hold anything; a broken check becomes none.
    pub fn normalized(self) -> Option<Self> {
        let finite = self.median_deg.is_finite()
            && self.max_deg.is_finite()
            && self
                .dots
                .iter()
                .all(|dot| dot.target.iter().chain(&dot.got).all(|v| v.is_finite()));

        finite.then_some(self)
    }
}

/// One check dot.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckDot {
    pub target: [f32; 2],
    pub got: [f32; 2],
}

/// What a fit learned for one eye.
#[derive(Debug, Clone, PartialEq)]
pub struct EyeFit {
    pub stage_a: GazeFit,

    /// Stage B: the graph curves of x and y.
    pub curves: [Vec<Point>; 2],
}

/// Fits both stages to the dots of one eye. `full_scale_deg` only converts the
/// misses to degrees for the report.
pub fn fit(dots: &[DotSample], full_scale_deg: f32) -> Result<EyeFit, String> {
    fit_with(dots, full_scale_deg, true)
}

/// [`fit`], with the second-order terms only when `second_order` is set: the
/// four-term stage A stays available to compare against offline.
pub fn fit_with(
    dots: &[DotSample],
    full_scale_deg: f32,
    second_order: bool,
) -> Result<EyeFit, String> {
    let dots: Vec<DotSample> = dots
        .iter()
        .copied()
        .filter(|dot| dot.raw.iter().chain(&dot.target).all(|v| v.is_finite()))
        .collect();

    if dots.len() < MIN_FIT_DOTS {
        return Err(format!(
            "only {} usable dots, {MIN_FIT_DOTS} needed",
            dots.len()
        ));
    }

    let (mean, scale) = spread(&dots).ok_or("the eye didn't move between the dots")?;
    let mut base = GazeFit {
        mean,
        scale,
        ..GazeFit::default()
    };

    // Drop the worst dot while it is an outlier, then fit again. The outliers are
    // judged on the four terms, which a stray dot can't bend around.
    let mut kept = dots.clone();
    let mut stage_a = fit_stage_a(base, &kept, false).ok_or("the dots don't fit a gaze")?;

    loop {
        let misses: Vec<f32> = kept.iter().map(|dot| miss(&stage_a, dot)).collect();
        let rms = (misses.iter().map(|m| m * m).sum::<f32>() / misses.len() as f32).sqrt();
        let limit = OUTLIER_FLOOR.max(OUTLIER_RMS * rms);
        let worst = misses
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .filter(|(_, miss)| **miss > limit)
            .map(|(index, _)| index);

        match worst {
            Some(index) if kept.len() > MIN_FIT_DOTS => {
                kept.remove(index);
                stage_a = fit_stage_a(base, &kept, false).ok_or("the dots don't fit a gaze")?;
            }
            Some(_) => return Err("too many dots missed; look at each dot until it closes".into()),
            None => break,
        }
    }

    // The second-order terms take only what the curves can't: they are fitted to
    // where the four-term curves needed each dot's corrected gaze to be. A bend that
    // only one axis has stays with its curve; fitted to the targets, the squares
    // would take it too, differently in each column the grid happens to have.
    // How far the kept dots reached: a dot looked away from, dropped above, must
    // not widen where the squares still bend.
    base.reach = [0, 1].map(|a| {
        kept.iter()
            .map(|dot| base.normalize(dot.raw)[a].abs())
            .fold(0.0, f32::max)
    });
    stage_a.reach = base.reach;

    if second_order && kept.len() >= MIN_SECOND_ORDER_DOTS {
        for _ in 0..SECOND_ORDER_ROUNDS {
            let curves = curves_for(&pairs_of(&stage_a, &kept));
            let built = curves
                .clone()
                .map(|points| crate::curve::MonotoneCubic::new(&points));
            let needed: Vec<DotSample> = kept
                .iter()
                .map(|dot| DotSample {
                    raw: dot.raw,
                    target: [0, 1].map(|a| invert(&curves[a], &built[a], dot.target[a])),
                })
                .collect();

            if let Some(second) = fit_stage_a(base, &needed, true) {
                stage_a = second;
            }
        }
    }

    let curves = curves_for(&pairs_of(&stage_a, &kept));

    // The report measures both stages together, the way the gaze will come out.
    let built = curves
        .clone()
        .map(|points| crate::curve::MonotoneCubic::new(&points));
    let squared: f32 = kept
        .iter()
        .map(|dot| {
            let u = stage_a.apply(dot.raw);
            let out = [built[0].eval(u[0]), built[1].eval(u[1])];

            (out[0] - dot.target[0]).powi(2) + (out[1] - dot.target[1]).powi(2)
        })
        .sum();

    stage_a.rms_deg = (squared / kept.len() as f32).sqrt() * full_scale_deg;
    stage_a.dots_used = kept.len() as u32;
    stage_a.dots_total = dots.len() as u32;

    Ok(EyeFit { stage_a, curves })
}

/// Each dot's (corrected gaze, target).
fn pairs_of(stage_a: &GazeFit, dots: &[DotSample]) -> Vec<([f32; 2], [f32; 2])> {
    dots.iter()
        .map(|dot| (stage_a.apply(dot.raw), dot.target))
        .collect()
}

/// Where the rising curve through `points` reaches `output`, by halving; held to
/// the curve's ends.
fn invert(points: &[Point], curve: &crate::curve::MonotoneCubic, output: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return output;
    };
    let (mut left, mut right) = (first.x, last.x);

    for _ in 0..40 {
        let middle = (left + right) / 2.0;

        if curve.eval(middle) < output {
            left = middle;
        } else {
            right = middle;
        }
    }

    (left + right) / 2.0
}

/// The mean and the spread (standard deviation) of the raw gaze, or `None` when
/// an axis barely moved.
fn spread(dots: &[DotSample]) -> Option<([f32; 2], [f32; 2])> {
    let n = dots.len() as f32;
    let mean = [0, 1].map(|a| dots.iter().map(|dot| dot.raw[a]).sum::<f32>() / n);
    let scale = [0, 1].map(|a| {
        (dots
            .iter()
            .map(|dot| (dot.raw[a] - mean[a]).powi(2))
            .sum::<f32>()
            / n)
            .sqrt()
    });

    scale.iter().all(|&s| s > 1e-4).then_some((mean, scale))
}

/// Stage A by least squares on `dots`, keeping `base`'s normalization and reach:
/// with the second-order terms from [`MIN_SECOND_ORDER_DOTS`] dots, with four
/// terms below that or without `second_order`.
fn fit_stage_a(base: GazeFit, dots: &[DotSample], second_order: bool) -> Option<GazeFit> {
    if second_order && dots.len() >= MIN_SECOND_ORDER_DOTS {
        let [x, y] = solve_terms::<7>(&base, dots)?;

        Some(GazeFit {
            x: [x[0], x[1], x[2], x[3]],
            y: [y[0], y[1], y[2], y[3]],
            x2: [x[4], x[5], x[6]],
            y2: [y[4], y[5], y[6]],
            ..base
        })
    } else {
        let [x, y] = solve_terms::<4>(&base, dots)?;

        Some(GazeFit {
            x,
            y,
            x2: [0.0; 3],
            y2: [0.0; 3],
            ..base
        })
    }
}

/// The first `N` terms' coefficients of x and y, by least squares with the ridge.
fn solve_terms<const N: usize>(base: &GazeFit, dots: &[DotSample]) -> Option<[[f32; N]; 2]> {
    let mut normal = [[0.0f64; N]; N];
    let mut targets = [[0.0f64; N]; 2];

    for dot in dots {
        let row = base.row(dot.raw).map(f64::from);

        for i in 0..N {
            for j in 0..N {
                normal[i][j] += row[i] * row[j];
            }
            for (axis, target) in targets.iter_mut().enumerate() {
                target[i] += row[i] * f64::from(dot.target[axis]);
            }
        }
    }

    for (i, ridge) in RIDGE.iter().take(N).enumerate() {
        normal[i][i] += ridge * dots.len() as f64;
    }

    let [Some(x), Some(y)] = targets.map(|target| lid::solve(normal, target)) else {
        return None;
    };

    Some([x.map(|c| c as f32), y.map(|c| c as f32)])
}

/// How far stage A puts a dot from its target, in output units.
fn miss(stage_a: &GazeFit, dot: &DotSample) -> f32 {
    let u = stage_a.apply(dot.raw);

    (u[0] - dot.target[0]).hypot(u[1] - dot.target[1])
}

/// Stage B of both axes from each dot's (corrected gaze, target).
fn curves_for(pairs: &[([f32; 2], [f32; 2])]) -> [Vec<Point>; 2] {
    [0, 1].map(|axis| stage_b(pairs, axis))
}

/// Stage B of one axis: the curve from stage A's output to the target, through
/// one point per row or column of dots, made monotone, with end points at ±1.
/// Too few rows or columns give the straight line.
fn stage_b(dots: &[([f32; 2], [f32; 2])], axis: usize) -> Vec<Point> {
    let straight = vec![Point::new(-1.0, -1.0), Point::new(1.0, 1.0)];

    // (corrected, target) of every dot, grouped by target.
    let mut pairs: Vec<(f32, f32)> = dots
        .iter()
        .map(|(corrected, target)| (corrected[axis], target[axis]))
        .collect();
    pairs.sort_by(|a, b| a.1.total_cmp(&b.1));

    let mut levels: Vec<(Vec<f32>, Vec<f32>)> = Vec::new();
    for (input, target) in pairs {
        match levels.last_mut() {
            Some((inputs, targets)) if target - mean(targets) < LEVEL_TOLERANCE => {
                inputs.push(input);
                targets.push(target);
            }
            _ => levels.push((vec![input], vec![target])),
        }
    }

    // One point per level: the median input, the mean target.
    let mut points: Vec<(f32, f32, usize)> = levels
        .into_iter()
        .map(|(mut inputs, targets)| {
            inputs.sort_by(f32::total_cmp);

            (inputs[inputs.len() / 2], mean(&targets), inputs.len())
        })
        .collect();

    // Pool neighbours until the inputs rise with the targets.
    let mut pooled: Vec<(f32, f32, usize)> = Vec::new();
    for point in points.drain(..) {
        pooled.push(point);

        while pooled.len() >= 2 && pooled[pooled.len() - 1].0 <= pooled[pooled.len() - 2].0 {
            let (b, a) = (pooled.pop().expect("two"), pooled.pop().expect("two"));
            let weight = (a.2 + b.2) as f32;

            pooled.push((
                (a.0 * a.2 as f32 + b.0 * b.2 as f32) / weight,
                (a.1 * a.2 as f32 + b.1 * b.2 as f32) / weight,
                a.2 + b.2,
            ));
        }
    }

    let inner: Vec<Point> = pooled
        .iter()
        .filter(|(input, ..)| input.abs() < CURVE_EDGE)
        .map(|&(input, target, _)| Point::new(input, target.clamp(-1.0, 1.0)))
        .collect();

    if inner.len() < 3 {
        return straight;
    }

    // The ends carry on the slope of the last two points, flat at worst.
    let end = |a: Point, b: Point, x: f32| {
        let slope = ((b.y - a.y) / (b.x - a.x)).max(0.0);

        Point::new(x, (b.y + slope * (x - b.x)).clamp(-1.0, 1.0))
    };
    let n = inner.len();
    let mut curve = vec![end(inner[1], inner[0], -1.0)];
    curve.extend(inner.iter().copied());
    curve.push(end(inner[n - 2], inner[n - 1], 1.0));

    // The ends must not undercut their neighbours.
    curve[0].y = curve[0].y.min(curve[1].y);
    curve[n + 1].y = curve[n + 1].y.max(curve[n].y);

    curve
}

fn mean(values: &[f32]) -> f32 {
    values.iter().sum::<f32>() / values.len().max(1) as f32
}
