//! Monotone cubic curves for the graph map mode, plus ready-made presets.

use serde::{Deserialize, Serialize};

use crate::layout::Domain;

/// Smallest horizontal distance between two curve points.
pub const MIN_POINT_GAP: f32 = 0.01;

/// A point of a curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Input (centered units).
    pub x: f32,

    /// Output (domain units).
    pub y: f32,
}

impl Point {
    /// Shorthand constructor.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// The straight line through the corners of `[lo, hi]`.
fn linear_points(lo: f32, hi: f32) -> Vec<Point> {
    vec![Point::new(lo, lo), Point::new(hi, hi)]
}

/// Forces points into a valid curve inside `[lo, hi]` on both axes.
///
/// Non-finite points are dropped, the rest is clamped, sorted by x and thinned
/// so neighbours keep [`MIN_POINT_GAP`]; fewer than two survivors give the
/// linear curve. Running it twice changes nothing.
pub fn normalize_points_in(points: &[Point], lo: f32, hi: f32) -> Vec<Point> {
    let mut sorted: Vec<Point> = points
        .iter()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .map(|p| Point::new(p.x.clamp(lo, hi), p.y.clamp(lo, hi)))
        .collect();

    // The sort is stable, so the earlier of two equal x wins the gap test.
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x));

    let mut kept: Vec<Point> = Vec::with_capacity(sorted.len());
    for point in sorted {
        if kept
            .last()
            .is_none_or(|last| point.x - last.x >= MIN_POINT_GAP)
        {
            kept.push(point);
        }
    }

    if kept.len() < 2 {
        return linear_points(lo, hi);
    }

    kept
}

/// Makes a signed curve point-symmetric through the origin, so
/// `f(-x) = -f(x)` and the centre keeps mapping to 0.
///
/// The right half (x > 0) is kept and mirrored, with the origin added
/// between; a curve with nothing right of 0 mirrors its left half instead.
/// Expects normalised points and returns normalised points; running it twice
/// changes nothing.
pub fn symmetrize_points(points: &[Point]) -> Vec<Point> {
    // Points this close to 0 would collide with the origin or their mirror.
    let half_gap = MIN_POINT_GAP / 2.0;

    let right: Vec<Point> = points.iter().copied().filter(|p| p.x > half_gap).collect();
    let half: Vec<Point> = if right.is_empty() {
        points
            .iter()
            .filter(|p| p.x < -half_gap)
            .map(|p| Point::new(-p.x, -p.y))
            .collect()
    } else {
        right
    };

    // `half` is sorted by x, so its reversed mirror is sorted too.
    let mut mirrored: Vec<Point> = half.iter().rev().map(|p| Point::new(-p.x, -p.y)).collect();
    mirrored.push(Point::new(0.0, 0.0));
    mirrored.extend_from_slice(&half);

    mirrored
}

/// [`normalize_points_in`] with the bounds of `domain`.
pub fn normalize_points(points: &[Point], domain: Domain) -> Vec<Point> {
    let (lo, hi) = domain.range();

    normalize_points_in(points, lo, hi)
}

/// Monotone cubic Hermite interpolation (Fritsch-Carlson), constant beyond
/// the end points.
#[derive(Debug, Clone, PartialEq)]
pub struct MonotoneCubic {
    xs: Vec<f32>,
    ys: Vec<f32>,
    tangents: Vec<f32>,
}

impl MonotoneCubic {
    /// Builds the interpolant. Expects normalised points (at least two,
    /// strictly increasing x); anything else is repaired on the way.
    pub fn new(points: &[Point]) -> Self {
        let points = normalize_points_in(points, f32::MIN / 2.0, f32::MAX / 2.0);
        let n = points.len();

        let xs: Vec<f32> = points.iter().map(|p| p.x).collect();
        let ys: Vec<f32> = points.iter().map(|p| p.y).collect();

        // Secant slopes between neighbours.
        let secants: Vec<f32> = (0..n - 1)
            .map(|k| (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k]))
            .collect();

        // Interior tangents average the secants unless the data turns around,
        // where a flat tangent keeps the curve from overshooting.
        let mut tangents = vec![0.0; n];
        tangents[0] = secants[0];
        tangents[n - 1] = secants[n - 2];
        for k in 1..n - 1 {
            tangents[k] = if secants[k - 1] * secants[k] <= 0.0 {
                0.0
            } else {
                (secants[k - 1] + secants[k]) / 2.0
            };
        }

        // Fritsch-Carlson limiter: keep each segment's scaled tangents inside
        // the circle of radius 3, which guarantees monotone segments.
        for k in 0..n - 1 {
            if secants[k] == 0.0 {
                tangents[k] = 0.0;
                tangents[k + 1] = 0.0;
                continue;
            }

            let a = tangents[k] / secants[k];
            let b = tangents[k + 1] / secants[k];
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();

                tangents[k] = t * a * secants[k];
                tangents[k + 1] = t * b * secants[k];
            }
        }

        Self { xs, ys, tangents }
    }

    /// The curve value at `x`; the end values extend flat to either side.
    pub fn eval(&self, x: f32) -> f32 {
        let last = self.xs.len() - 1;

        if x.is_nan() || x <= self.xs[0] {
            return self.ys[0];
        }
        if x >= self.xs[last] {
            return self.ys[last];
        }

        // Segment k holds x: xs[k] <= x < xs[k + 1].
        let k = self.xs.partition_point(|&p| p <= x) - 1;
        let h = self.xs[k + 1] - self.xs[k];
        let t = (x - self.xs[k]) / h;
        let (t2, t3) = (t * t, t * t * t);

        // Cubic Hermite basis functions.
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;

        h00 * self.ys[k]
            + h10 * h * self.tangents[k]
            + h01 * self.ys[k + 1]
            + h11 * h * self.tangents[k + 1]
    }

    /// `n` evenly spaced samples (at least 2) over the whole `domain`.
    pub fn sample(&self, domain: Domain, n: usize) -> Vec<Point> {
        let (lo, hi) = domain.range();
        let n = n.max(2);

        (0..n)
            .map(|i| {
                let x = lo + (hi - lo) * i as f32 / (n - 1) as f32;

                Point::new(x, self.eval(x))
            })
            .collect()
    }
}

/// Id, i18n key and easing function on `[0, 1]` of a preset.
type Shape = (&'static str, &'static str, fn(f32) -> f32);

/// A named starting curve offered by the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    /// Stable identifier.
    pub id: String,

    /// i18n key of the display name.
    pub label_key: String,

    /// The curve, valid for the domain it was made for.
    pub points: Vec<Point>,
}

/// The preset curves for `domain`: linear, easeIn, easeOut and easeInOut.
///
/// Unit presets use 5 points. Signed presets mirror the positive half through
/// the origin and use 7 points so the easing bends the same way on both sides.
pub fn presets(domain: Domain) -> Vec<Preset> {
    // Shapes on [0, 1]: a power curve or smoothstep.
    let shapes: [Shape; 4] = [
        ("linear", "curve_preset_linear", |x| x),
        ("easeIn", "curve_preset_ease_in", |x| x * x),
        ("easeOut", "curve_preset_ease_out", |x| {
            1.0 - (1.0 - x) * (1.0 - x)
        }),
        ("easeInOut", "curve_preset_ease_in_out", |x| {
            x * x * (3.0 - 2.0 * x)
        }),
    ];

    shapes
        .iter()
        .map(|&(id, label_key, f)| {
            let points = match domain {
                Domain::Unit => [0.0, 0.25, 0.5, 0.75, 1.0]
                    .iter()
                    .map(|&x| Point::new(x, f(x)))
                    .collect(),
                Domain::Signed => {
                    // Odd symmetry keeps 0 at 0.
                    let halves = [1.0, 2.0 / 3.0, 1.0 / 3.0];
                    let mut points: Vec<Point> =
                        halves.iter().map(|&x| Point::new(-x, -f(x))).collect();

                    points.push(Point::new(0.0, 0.0));
                    points.extend(halves.iter().rev().map(|&x| Point::new(x, f(x))));
                    points
                }
            };

            Preset {
                id: id.to_owned(),
                label_key: label_key.to_owned(),
                points,
            }
        })
        .collect()
}
