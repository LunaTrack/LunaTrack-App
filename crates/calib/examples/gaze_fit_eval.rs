//! Compares gaze fits offline on the dot runs the app keeps (`gaze-runs/run-*.json`
//! in its state folder), and prints what the misses say about the eye.
//!
//! ```text
//! cargo run -p calib --example gaze_fit_eval -- <run.json | folder>...
//! ```
//!
//! A folder stands for every `run-*.json` in it. For each run and eye:
//!
//! - **Fit**: the training RMS, and the leave-one-out RMS and largest miss of each
//!   model: every dot predicted by a fit on the others. Training RMS always drops
//!   as a model grows, so only the left-out misses can tell models apart.
//! - **13 vs 17**: with the four half-way corners, a fit on the first 13 dots
//!   predicts them, against the leave-one-out miss on all 17.
//! - **Check**: the check dots, which no fit saw, through each model fitted on all
//!   the dots, with the center at 0. Mean signed misses show a steady offset.
//! - **Dots**: each dot's miss under the first model's fit on all dots, its spread
//!   and its lid.
//! - **Arc**: on the top and bottom rows, the corners' y miss minus the middle
//!   dot's. Below 0 means the corners read lower: the pupil's path bends.
//! - **Lid**: how the y miss follows the lid once the lid's own rise with the gaze
//!   (a quadratic in the target's y) is taken out. A strong link points at the lid
//!   covering the pupil rather than at the eye's shape.
//!
//! Misses are in degrees, got minus target, so + is to the right or up. New models
//! go in [`models`].

use std::fs;
use std::path::{Path, PathBuf};

use calib::gaze_fit::{self, EyeFit};
use calib::{
    AxisParams, Domain, DotRecord, DotSample, EyeRun, GazeRun, MapMode, MonotoneCubic, Point,
};

/// Number of dots before the half-way corners.
const BASE_DOTS: usize = 13;

/// Targets this close (output units) count as one row or column.
const SAME_LEVEL: f32 = 0.03;

/// How far from 0 (output units) a row's middle dot may be: an eye off the head's
/// middle sees the dot straight ahead about 1° to the side.
const MIDDLE_REACH: f32 = 0.1;

/// A gaze map from raw gaze to output units, fitted on some dots.
type Predict = Box<dyn Fn([f32; 2]) -> [f32; 2]>;

/// A way to fit a gaze map, by name.
struct Model {
    name: &'static str,
    fit: fn(&[DotSample], f32) -> Option<Fitted>,
}

/// A fitted map and its training RMS in degrees.
struct Fitted {
    predict: Predict,
    rms_deg: f32,
}

/// The models compared. The first is the app's.
fn models() -> Vec<Model> {
    vec![
        Model {
            name: "current (stage A + curves)",
            fit: fit_current,
        },
        Model {
            name: "stage A terms, no curves",
            fit: fit_linear,
        },
        Model {
            name: "second order, no curves",
            fit: fit_second_order,
        },
        Model {
            name: "second order + curves",
            fit: fit_second_order_curves,
        },
    ]
}

/// The second-order terms as stage A, then the app's curves on its output.
fn fit_second_order_curves(dots: &[DotSample], full_scale_deg: f32) -> Option<Fitted> {
    let (stage_a, curves) = second_order_stages(dots)?;
    let built = curves.map(|points| MonotoneCubic::new(&points));
    let predict = move |raw: [f32; 2]| {
        let u = stage_a(raw);
        [built[0].eval(u[0]), built[1].eval(u[1])]
    };
    let misses: Vec<f32> = dots
        .iter()
        .map(|dot| {
            let got = predict(dot.raw);
            (got[0] - dot.target[0]).hypot(got[1] - dot.target[1])
        })
        .collect();

    Some(Fitted {
        predict: Box::new(predict),
        rms_deg: rms(&misses) * full_scale_deg,
    })
}

/// The second-order stage A on `dots` and the curves on its output.
fn second_order_stages(dots: &[DotSample]) -> Option<(Predict, [Vec<Point>; 2])> {
    let stage_a = least_squares::<7>(dots, |x, y| [x, y, x * y, 1.0, x * x, y * y, x * x * y])?;
    let pairs: Vec<([f32; 2], [f32; 2])> = dots
        .iter()
        .map(|dot| (stage_a(dot.raw), dot.target))
        .collect();
    let curves = gaze_fit::curves_for(&pairs);

    Some((stage_a, curves))
}

/// Stage A's terms (`x, y, xy, 1`) by least squares, without the curves: the
/// baseline the second-order terms are judged against.
fn fit_linear(dots: &[DotSample], full_scale_deg: f32) -> Option<Fitted> {
    fit_terms::<4>(dots, full_scale_deg, |x, y| [x, y, x * y, 1.0])
}

/// Stage A's terms plus `x², y², x²·y`: a gain that changes along x, and a row
/// that bends.
fn fit_second_order(dots: &[DotSample], full_scale_deg: f32) -> Option<Fitted> {
    fit_terms::<7>(dots, full_scale_deg, |x, y| {
        [x, y, x * y, 1.0, x * x, y * y, x * x * y]
    })
}

/// A least-squares map on `terms` of the raw gaze, with its training RMS.
fn fit_terms<const N: usize>(
    dots: &[DotSample],
    full_scale_deg: f32,
    terms: fn(f64, f64) -> [f64; N],
) -> Option<Fitted> {
    let predict = least_squares::<N>(dots, terms)?;
    let misses: Vec<f32> = dots
        .iter()
        .map(|dot| {
            let got = predict(dot.raw);
            (got[0] - dot.target[0]).hypot(got[1] - dot.target[1])
        })
        .collect();

    Some(Fitted {
        predict,
        rms_deg: rms(&misses) * full_scale_deg,
    })
}

/// The least-squares map per output axis on `terms` of the raw gaze, centered and
/// scaled on the dots so the squares stay well conditioned.
fn least_squares<const N: usize>(
    dots: &[DotSample],
    terms: fn(f64, f64) -> [f64; N],
) -> Option<Predict> {
    if dots.len() < N + 1 {
        return None;
    }

    let count = dots.len() as f64;
    let mean =
        [0, 1].map(|axis| dots.iter().map(|dot| f64::from(dot.raw[axis])).sum::<f64>() / count);
    let scale = [0, 1].map(|axis| {
        let variance = dots
            .iter()
            .map(|dot| (f64::from(dot.raw[axis]) - mean[axis]).powi(2))
            .sum::<f64>()
            / count;
        variance.sqrt().max(1e-6)
    });
    let features = move |raw: [f32; 2]| {
        let [x, y] = [0, 1].map(|axis| (f64::from(raw[axis]) - mean[axis]) / scale[axis]);
        terms(x, y)
    };

    let mut weights = [[0.0; N]; 2];
    for (axis, weight) in weights.iter_mut().enumerate() {
        let mut a = [[0.0; N]; N];
        let mut b = [0.0; N];
        for dot in dots {
            let f = features(dot.raw);
            for row in 0..N {
                for col in 0..N {
                    a[row][col] += f[row] * f[col];
                }
                b[row] += f[row] * f64::from(dot.target[axis]);
            }
        }
        *weight = calib::lid::solve(a, b)?;
    }

    Some(Box::new(move |raw: [f32; 2]| {
        let f = features(raw);
        weights.map(|weight| weight.iter().zip(f).map(|(w, v)| w * v).sum::<f64>() as f32)
    }))
}

/// The app's fit: stage A, then the per-axis curves.
fn fit_current(dots: &[DotSample], full_scale_deg: f32) -> Option<Fitted> {
    let fit = gaze_fit::fit(dots, full_scale_deg).ok()?;
    let rms_deg = fit.stage_a.rms_deg;

    Some(Fitted {
        predict: through(fit),
        rms_deg,
    })
}

/// Both stages of `fit`, as the engine runs them with the center at 0.
fn through(fit: EyeFit) -> Predict {
    let curves = fit.curves.map(|points| MonotoneCubic::new(&points));
    let stage_a = fit.stage_a;

    Box::new(move |raw| {
        let u = stage_a.apply(raw);

        [curves[0].eval(u[0]), curves[1].eval(u[1])]
    })
}

fn main() {
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        eprintln!("usage: gaze_fit_eval <run.json | folder>...");
        std::process::exit(2);
    }

    let mut files = Vec::new();
    for path in &paths {
        match run_files(path) {
            Ok(found) => files.extend(found),
            Err(error) => eprintln!("{}: {error}", path.display()),
        }
    }

    let models = models();
    let mut summary: Vec<(String, Vec<Option<f32>>)> = Vec::new();
    let mut last_dots: Vec<(String, Vec<DotSample>)> = Vec::new();

    for file in files {
        let run = match read_run(&file) {
            Ok(run) => run,
            Err(error) => {
                eprintln!("{}: {error}", file.display());
                continue;
            }
        };
        let name = file
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());

        println!(
            "=== {name}  model {}",
            run.context.model.as_deref().unwrap_or("?")
        );

        for eye in &run.eyes {
            if eye.dots.is_empty() {
                let base = last_dots.iter().find(|(side, _)| *side == eye.side);
                if let Some((_, dots)) = base {
                    report_recenter_models(eye, dots, run.full_scale_deg, &models);
                }
                continue;
            }

            let loo = report_eye(eye, run.full_scale_deg, &models);
            summary.push((format!("{name} {}", eye.side), loo));
            last_dots.retain(|(side, _)| *side != eye.side);
            last_dots.push((eye.side.clone(), samples(&eye.dots)));
        }
        println!();
    }

    if summary.len() > 1 {
        println!("=== leave-one-out RMS (deg) per run and eye");
        for (label, values) in &summary {
            let cells: Vec<String> = values.iter().map(|value| cell(*value)).collect();
            println!("{label:40} {}", cells.join("  "));
        }
        for (index, model) in models.iter().enumerate() {
            let values: Vec<f32> = summary.iter().filter_map(|(_, v)| v[index]).collect();
            if !values.is_empty() {
                let mean = values.iter().sum::<f32>() / values.len() as f32;
                println!("mean {:35} {mean:.2} over {}", model.name, values.len());
            }
        }
    }
}

/// `path` itself, or the `run-*.json` files in it, sorted.
fn run_files(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    if !path.is_dir() {
        return Ok(vec![path.to_owned()]);
    }

    let mut files: Vec<PathBuf> = fs::read_dir(path)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("run-") && name.ends_with(".json"))
        })
        .collect();
    files.sort();

    Ok(files)
}

fn read_run(path: &Path) -> Result<GazeRun, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;

    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// Prints one eye's report; returns each model's leave-one-out RMS.
fn report_eye(eye: &EyeRun, full_scale_deg: f32, models: &[Model]) -> Vec<Option<f32>> {
    // A precise recenter's record has no fit dots, only the five it moved the center
    // by; what each still misses after the move shows how well the fit holds there.
    if eye.dots.is_empty() && !eye.recenter.is_empty() {
        println!(
            "--- {} eye: a precise recenter, {} dots",
            eye.side,
            eye.recenter.len()
        );
        report_recenter(eye, full_scale_deg);
        return vec![None; models.len()];
    }

    let dots = samples(&eye.dots);
    let checks = samples(&eye.check);
    let deg = |value: f32| value * full_scale_deg;

    println!(
        "--- {} eye: {} of {} dots usable, {} of {} check dots",
        eye.side,
        dots.len(),
        eye.dots.len(),
        checks.len(),
        eye.check.len()
    );
    if dots.len() < gaze_fit::MIN_FIT_DOTS + 1 {
        println!("too few dots to compare fits");
        return vec![None; models.len()];
    }

    // Fit, leave-one-out, and the check, per model.
    println!(
        "{:32} {:>8} {:>8} {:>8} {:>9} {:>9} {:>9}",
        "model", "train", "loo rms", "loo max", "check med", "check dx", "check dy"
    );
    let mut loo_rms = Vec::new();
    for model in models {
        let fitted = (model.fit)(&dots, full_scale_deg);
        let loo = leave_one_out(model, &dots, full_scale_deg);
        let rms = (!loo.is_empty()).then(|| rms(&loo));

        let check = fitted.as_ref().map(|fitted| {
            let misses: Vec<[f32; 2]> = checks
                .iter()
                .filter_map(|dot| miss(&fitted.predict, dot))
                .map(|m| m.map(deg))
                .collect();
            misses
        });
        let (check_median, check_dx, check_dy) = match check.as_deref() {
            Some(misses) if !misses.is_empty() => {
                let mut lengths: Vec<f32> = misses.iter().map(|m| m[0].hypot(m[1])).collect();
                lengths.sort_by(f32::total_cmp);
                (
                    Some(lengths[lengths.len() / 2]),
                    Some(mean(misses.iter().map(|m| m[0]))),
                    Some(mean(misses.iter().map(|m| m[1]))),
                )
            }
            _ => (None, None, None),
        };

        println!(
            "{:32} {:>8} {:>8} {:>8} {:>9} {:>9} {:>9}",
            model.name,
            cell(fitted.as_ref().map(|fitted| fitted.rms_deg)),
            cell(rms.map(deg)),
            cell(loo.iter().copied().reduce(f32::max).map(deg)),
            cell(check_median),
            cell(check_dx),
            cell(check_dy),
        );
        loo_rms.push(rms.map(deg));
    }

    // The first 13 dots predicting the half-way corners.
    if dots.len() > BASE_DOTS && eye.dots.len() > BASE_DOTS {
        let base = samples(&eye.dots[..BASE_DOTS]);
        let corners = samples(&eye.dots[BASE_DOTS..]);

        println!("13 vs 17, miss at the half-way corners (deg):");
        for model in models {
            let from_13 = (model.fit)(&base, full_scale_deg).map(|fitted| {
                let misses: Vec<f32> = corners
                    .iter()
                    .filter_map(|dot| miss(&fitted.predict, dot))
                    .map(|m| m[0].hypot(m[1]))
                    .collect();
                rms(&misses)
            });
            let loo_17: Vec<f32> = corners
                .iter()
                .filter_map(|corner| {
                    let others: Vec<DotSample> =
                        dots.iter().copied().filter(|dot| dot != corner).collect();
                    let fitted = (model.fit)(&others, full_scale_deg)?;
                    miss(&fitted.predict, corner).map(|m| m[0].hypot(m[1]))
                })
                .collect();

            println!(
                "  {:30} fit on 13: {}  left out of 17: {}",
                model.name,
                cell(from_13.map(deg)),
                cell((!loo_17.is_empty()).then(|| deg(rms(&loo_17)))),
            );
        }
    }

    // Per dot, under the first model on all dots.
    let Some(fitted) = models
        .first()
        .and_then(|model| (model.fit)(&dots, full_scale_deg))
    else {
        println!("the first model doesn't fit");
        return loo_rms;
    };
    println!(
        "{:>14} {:>7} {:>7} {:>13} {:>6} {:>6}",
        "target (deg)", "dx", "dy", "iqr x/y (deg)", "kept", "lid"
    );
    let mut rows: Vec<([f32; 2], [f32; 2], Option<f32>)> = Vec::new();
    for record in &eye.dots {
        let target = record.target.map(deg);
        let got = record
            .raw
            .map(|raw| {
                let out = (fitted.predict)(raw);
                [
                    deg(out[0] - record.target[0]),
                    deg(out[1] - record.target[1]),
                ]
            })
            .filter(|m| m.iter().all(|v| v.is_finite()));

        println!(
            "{:>6.1},{:>6.1} {:>7} {:>7} {:>6.2}/{:<6.2} {:>3}/{:<3} {:>6}",
            target[0],
            target[1],
            cell(got.map(|m| m[0])),
            cell(got.map(|m| m[1])),
            deg(record.iqr[0]),
            deg(record.iqr[1]),
            record.kept,
            record.samples,
            record
                .lid
                .map_or_else(|| "-".to_owned(), |lid| format!("{lid:.3}")),
        );
        if let Some(m) = got {
            rows.push((record.target, m, record.lid));
        }
    }

    report_arc(&rows, full_scale_deg);
    report_lid(&rows);

    loo_rms
}

/// The corners' y miss minus the middle dot's, on the top and the bottom row.
fn report_arc(rows: &[([f32; 2], [f32; 2], Option<f32>)], full_scale_deg: f32) {
    let top = rows.iter().map(|row| row.0[1]).fold(f32::MIN, f32::max);
    let bottom = rows.iter().map(|row| row.0[1]).fold(f32::MAX, f32::min);

    for (label, level) in [("top", top), ("bottom", bottom)] {
        let row: Vec<&([f32; 2], [f32; 2], Option<f32>)> = rows
            .iter()
            .filter(|row| (row.0[1] - level).abs() < SAME_LEVEL)
            .collect();
        let middle = row.iter().find(|row| row.0[0].abs() < MIDDLE_REACH);
        let corners: Vec<f32> = row
            .iter()
            .filter(|row| row.0[0].abs() > 0.5)
            .map(|row| row.1[1])
            .collect();

        if let (Some(middle), false) = (middle, corners.is_empty()) {
            println!(
                "arc, {label} row ({:.0} deg): corners' dy minus middle's {:+.2} deg",
                level * full_scale_deg,
                mean(corners.iter().copied()) - middle.1[1]
            );
        }
    }
}

/// How the y miss follows the lid, past the lid's own rise with the gaze.
fn report_lid(rows: &[([f32; 2], [f32; 2], Option<f32>)]) {
    let with_lid: Vec<(f32, f32, f32)> = rows
        .iter()
        .filter_map(|row| row.2.map(|lid| (row.0[1], row.1[1], lid)))
        .collect();
    if with_lid.len() < 5 {
        return;
    }

    // The lid's quadratic in the target's y, by least squares.
    let mut normal = [[0.0f64; 3]; 3];
    let mut right = [0.0f64; 3];
    for &(ty, _, lid) in &with_lid {
        let row = [1.0, f64::from(ty), f64::from(ty * ty)];
        for i in 0..3 {
            for j in 0..3 {
                normal[i][j] += row[i] * row[j];
            }
            right[i] += row[i] * f64::from(lid);
        }
    }
    let Some(c) = calib::lid::solve(normal, right) else {
        return;
    };

    let lid_left: Vec<f32> = with_lid
        .iter()
        .map(|&(ty, _, lid)| {
            let ty = f64::from(ty);
            lid - (c[0] + c[1] * ty + c[2] * ty * ty) as f32
        })
        .collect();
    let dy: Vec<f32> = with_lid.iter().map(|row| row.1).collect();

    println!(
        "lid: correlation of dy with the lid past its rise with the gaze {:+.2} over {} dots",
        correlation(&dy, &lid_left),
        with_lid.len()
    );
}

/// Each precise recenter dot's miss in degrees under the fit, curves and center the
/// recenter left, as the engine maps the gaze: the curve of the fit's output minus
/// the center.
fn report_recenter(eye: &EyeRun, full_scale_deg: f32) {
    let (Some(fit), Some(curves)) = (eye.fit, eye.curves.as_ref()) else {
        println!("no fit and curves in the record");
        return;
    };
    let curves = curves.clone().map(|points| MonotoneCubic::new(&points));
    let deg = |value: f32| value * full_scale_deg;

    println!(
        "{:>16} {:>8} {:>8} {:>8}",
        "target (deg)", "dx", "dy", "miss"
    );
    for record in &eye.recenter {
        let Some(raw) = record.raw else {
            println!(
                "{:>7.1} {:>7.1}  unusable",
                deg(record.target[0]),
                deg(record.target[1])
            );
            continue;
        };
        let u = fit.apply(raw);
        let got = [0, 1].map(|axis| curves[axis].eval(u[axis] - eye.center[axis]));
        let m = [0, 1].map(|axis| deg(got[axis] - record.target[axis]));

        println!(
            "{:>7.1} {:>7.1}  {:>8.2} {:>8.2} {:>8.2}",
            deg(record.target[0]),
            deg(record.target[1]),
            m[0],
            m[1],
            m[0].hypot(m[1])
        );
    }
}

/// A precise recenter's dots through each model fitted on the last dot run before
/// it, after the offset-only recenter. What is left is the map's shape against the
/// eye now. The current model moves its center before the curves, as the app does;
/// the others have no curves, so their map shifts by the mean miss.
fn report_recenter_models(eye: &EyeRun, base: &[DotSample], full_scale_deg: f32, models: &[Model]) {
    let dots = samples(&eye.recenter);
    if dots.is_empty() {
        return;
    }
    let deg = |value: f32| value * full_scale_deg;

    println!("fits on the last dot run, then the offset-only recenter (miss per dot, deg):");
    if let Some(left) = app_recenter(base, &dots, full_scale_deg) {
        let cells: Vec<String> = left.iter().map(|value| format!("{value:5.2}")).collect();
        println!(
            "{:32} {}  rms {:.2}",
            models[0].name,
            cells.join(" "),
            rms(&left)
        );
    }
    if let Some((stage_a, curves)) = second_order_stages(base) {
        let left = recenter_through(&stage_a, curves, &dots, full_scale_deg);
        let cells: Vec<String> = left.iter().map(|value| format!("{value:5.2}")).collect();
        println!(
            "{:32} {}  rms {:.2}",
            "second order + curves",
            cells.join(" "),
            rms(&left)
        );
    }
    // The models without curves shift their output by the mean miss.
    for model in models[1..]
        .iter()
        .filter(|model| model.name.ends_with("no curves"))
    {
        let Some(fitted) = (model.fit)(base, full_scale_deg) else {
            continue;
        };
        let misses: Vec<[f32; 2]> = dots
            .iter()
            .filter_map(|dot| miss(&fitted.predict, dot))
            .collect();
        let offset = [0, 1].map(|axis| mean(misses.iter().map(|m| m[axis])));
        let left: Vec<f32> = misses
            .iter()
            .map(|m| deg(m[0] - offset[0]).hypot(deg(m[1] - offset[1])))
            .collect();
        let cells: Vec<String> = left.iter().map(|value| format!("{value:5.2}")).collect();

        println!(
            "{:32} {}  rms {:.2}",
            model.name,
            cells.join(" "),
            rms(&left)
        );
    }
}

/// The current fit on `base`, recentered on `dots` as the precise recenter does:
/// the center is the mean of stage A's output minus what reads each target through
/// the curves. Returns each dot's miss in degrees.
fn app_recenter(base: &[DotSample], dots: &[DotSample], full_scale_deg: f32) -> Option<Vec<f32>> {
    let fit = gaze_fit::fit(base, full_scale_deg).ok()?;
    let stage_a = fit.stage_a;

    Some(recenter_through(
        &|raw| stage_a.apply(raw),
        fit.curves,
        dots,
        full_scale_deg,
    ))
}

/// `dots` through a stage A and curves, with the center moved before the curves by
/// the dots' mean miss, as the precise recenter does. Each dot's miss in degrees.
fn recenter_through(
    stage_a: &dyn Fn([f32; 2]) -> [f32; 2],
    curves: [Vec<Point>; 2],
    dots: &[DotSample],
    full_scale_deg: f32,
) -> Vec<f32> {
    let axes = curves.map(|curve| AxisParams {
        curve,
        ..AxisParams::default_for(Domain::Signed)
    });
    let center = [0, 1].map(|axis| {
        mean(dots.iter().map(|dot| {
            stage_a(dot.raw)[axis]
                - axes[axis].centered_for(Domain::Signed, MapMode::Graph, dot.target[axis])
        }))
    });

    dots.iter()
        .map(|dot| {
            let u = stage_a(dot.raw);
            let m = [0, 1].map(|axis| {
                axes[axis].evaluate(Domain::Signed, MapMode::Graph, u[axis] - center[axis])
                    - dot.target[axis]
            });
            m[0].hypot(m[1]) * full_scale_deg
        })
        .collect()
}

/// The usable dots of `records` as fit samples.
fn samples(records: &[DotRecord]) -> Vec<DotSample> {
    records
        .iter()
        .filter_map(|record| {
            record.raw.map(|raw| DotSample {
                raw,
                target: record.target,
            })
        })
        .collect()
}

/// Each dot's miss (output units) under a fit on the others.
fn leave_one_out(model: &Model, dots: &[DotSample], full_scale_deg: f32) -> Vec<f32> {
    (0..dots.len())
        .filter_map(|left_out| {
            let others: Vec<DotSample> = dots
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != left_out)
                .map(|(_, dot)| *dot)
                .collect();
            let fitted = (model.fit)(&others, full_scale_deg)?;

            miss(&fitted.predict, &dots[left_out]).map(|m| m[0].hypot(m[1]))
        })
        .collect()
}

/// Got minus target, per axis, in output units.
fn miss(predict: &Predict, dot: &DotSample) -> Option<[f32; 2]> {
    let got = predict(dot.raw);
    let m = [got[0] - dot.target[0], got[1] - dot.target[1]];

    m.iter().all(|value| value.is_finite()).then_some(m)
}

fn rms(values: &[f32]) -> f32 {
    (values.iter().map(|v| v * v).sum::<f32>() / values.len().max(1) as f32).sqrt()
}

fn mean(values: impl Iterator<Item = f32>) -> f32 {
    let (sum, count) = values.fold((0.0, 0), |(sum, count), v| (sum + v, count + 1));

    sum / count.max(1) as f32
}

fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let (ma, mb) = (mean(a.iter().copied()), mean(b.iter().copied()));
    let cov: f32 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let va: f32 = a.iter().map(|x| (x - ma).powi(2)).sum();
    let vb: f32 = b.iter().map(|y| (y - mb).powi(2)).sum();

    cov / (va * vb).sqrt().max(1e-12)
}

/// A number for a table, or a dash.
fn cell(value: Option<f32>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| format!("{value:.2}"))
}
