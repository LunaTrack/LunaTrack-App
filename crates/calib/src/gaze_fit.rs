//! The gaze correction a VR dot calibration learns.
//!
//! A camera that sees the eye from below and to the side doesn't give x and y
//! that each follow one direction: they mix, flip and bend. The dot calibration
//! shows targets at known angles and fits, per eye, two stages:
//!
//! - **Stage A**, a 2D correction of the raw gaze `(x, y)` toward the target
//!   angles: `u = a·x + b·y + c·x·y + d` per output axis, by least squares with a
//!   small ridge. It takes the mixing, the signs and the offset. Dots that don't
//!   fit (a look away, a blink the gate missed) are dropped one at a time.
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
/// for the linear terms, more for the cross term, which only a full grid pins down.
const RIDGE: [f64; 4] = [1e-4, 1e-4, 0.05, 0.0];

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
/// on the raw gaze moved by `mean` and divided by `scale` first, which keeps the
/// numbers in a range the fit handles well.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GazeFit {
    pub mean: [f32; 2],
    pub scale: [f32; 2],
    pub x: [f32; 4],
    pub y: [f32; 4],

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
            rms_deg: 0.0,
            dots_used: 0,
            dots_total: 0,
        }
    }
}

impl GazeFit {
    /// The corrected gaze of raw gaze `raw`.
    pub fn apply(&self, raw: [f32; 2]) -> [f32; 2] {
        let [x, y] = self.normalize(raw);
        let row = [x, y, x * y, 1.0];
        let dot = |c: &[f32; 4]| c.iter().zip(row).map(|(c, v)| c * v).sum::<f32>();

        [dot(&self.x), dot(&self.y)]
    }

    /// A file edited by hand can hold anything; a broken fit becomes no fit.
    pub fn normalized(self) -> Option<Self> {
        let finite = self
            .mean
            .iter()
            .chain(&self.scale)
            .chain(&self.x)
            .chain(&self.y)
            .all(|value| value.is_finite());
        let scaled = self.scale.iter().all(|&s| s.abs() > 1e-6);

        (finite && scaled).then_some(self)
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
    let base = GazeFit {
        mean,
        scale,
        ..GazeFit::default()
    };

    // Drop the worst dot while it is an outlier, then fit again.
    let mut kept = dots.clone();
    let mut stage_a = fit_stage_a(base, &kept).ok_or("the dots don't fit a gaze")?;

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
                stage_a = fit_stage_a(base, &kept).ok_or("the dots don't fit a gaze")?;
            }
            Some(_) => return Err("too many dots missed; look at each dot until it closes".into()),
            None => break,
        }
    }

    let pairs: Vec<([f32; 2], [f32; 2])> = kept
        .iter()
        .map(|dot| (stage_a.apply(dot.raw), dot.target))
        .collect();
    let curves = curves_for(&pairs);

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

/// Stage A by least squares on `dots`, keeping `base`'s normalization.
fn fit_stage_a(base: GazeFit, dots: &[DotSample]) -> Option<GazeFit> {
    let mut normal = [[0.0f64; 4]; 4];
    let mut targets = [[0.0f64; 4]; 2];

    for dot in dots {
        let [x, y] = base.normalize(dot.raw).map(f64::from);
        let row = [x, y, x * y, 1.0];

        for i in 0..4 {
            for j in 0..4 {
                normal[i][j] += row[i] * row[j];
            }
            for (axis, target) in targets.iter_mut().enumerate() {
                target[i] += row[i] * f64::from(dot.target[axis]);
            }
        }
    }

    for (i, ridge) in RIDGE.iter().enumerate() {
        normal[i][i] += ridge * dots.len() as f64;
    }

    let solved = targets.map(|target| lid::solve(normal, target));
    let [Some(x), Some(y)] = solved else {
        return None;
    };

    Some(GazeFit {
        x: x.map(|c| c as f32),
        y: y.map(|c| c as f32),
        ..base
    })
}

/// How far stage A puts a dot from its target, in output units.
fn miss(stage_a: &GazeFit, dot: &DotSample) -> f32 {
    let u = stage_a.apply(dot.raw);

    (u[0] - dot.target[0]).hypot(u[1] - dot.target[1])
}

/// Stage B of both axes from each dot's (corrected gaze, target). Public so other
/// stage A forms can be tried offline with the same curves.
pub fn curves_for(pairs: &[([f32; 2], [f32; 2])]) -> [Vec<Point>; 2] {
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
