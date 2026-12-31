//! The VR dot calibration: the gaze fit, the engine's correction and the dots job.

use calib::gaze_fit::{self, EyeFit};
use calib::{
    AxisKey, AxisOutput, AxisParams, Calibration, Domain, DotSample, DotWindow, Engine, FilterMode,
    FilterSettings, FilterTuning, GazeCheck, GazeFit, GazeRun, Job, JobKind, JobPhase, JobStep,
    Layout, MapMode, MonotoneCubic, Outputs, Point, RawFrame, RunContext, StepAt,
};

const FULL_SCALE: f32 = 30.0;

/// The default 13 dots, in output units.
fn grid() -> Vec<[f32; 2]> {
    [
        (0.0, 0.0),
        (-25.0, 18.0),
        (0.0, 18.0),
        (25.0, 18.0),
        (25.0, 0.0),
        (25.0, -18.0),
        (0.0, -18.0),
        (-25.0, -18.0),
        (-25.0, 0.0),
        (-12.5, 0.0),
        (12.5, 0.0),
        (0.0, 9.0),
        (0.0, -9.0),
    ]
    .iter()
    .map(|&(x, y)| [x / FULL_SCALE, y / FULL_SCALE])
    .collect()
}

/// A camera that sees the eye turned, sheared, flipped in x and off center: the
/// raw gaze of a target.
fn camera(target: [f32; 2]) -> [f32; 2] {
    let (s, c) = 20f32.to_radians().sin_cos();
    let [x, y] = target;

    [
        -(c * x - s * y) * 0.4 + 0.1,
        (s * x + c * y + 0.3 * x) * 0.3 - 0.05,
    ]
}

/// Both stages of a fit on raw gaze `raw`.
fn through(fit: &EyeFit, raw: [f32; 2]) -> [f32; 2] {
    let u = fit.stage_a.apply(raw);
    let curves = fit.curves.clone().map(|points| MonotoneCubic::new(&points));

    [curves[0].eval(u[0]), curves[1].eval(u[1])]
}

fn miss_deg(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]) * FULL_SCALE
}

fn samples(raw_of: impl Fn([f32; 2]) -> [f32; 2]) -> Vec<DotSample> {
    grid()
        .into_iter()
        .map(|target| DotSample {
            raw: raw_of(target),
            target,
        })
        .collect()
}

#[test]
fn a_turned_and_flipped_camera_is_undone() {
    // Property: stage A takes back a rotation, a shear, a flip and an offset, so
    // every dot comes out where it was shown.
    let fit = gaze_fit::fit(&samples(camera), FULL_SCALE).expect("fit");

    for target in grid() {
        let out = through(&fit, camera(target));

        assert!(miss_deg(out, target) < 0.2, "{target:?} -> {out:?}");
    }
    assert_eq!(fit.stage_a.dots_used, 13);
    assert!(fit.stage_a.rms_deg < 0.2, "{}", fit.stage_a.rms_deg);
}

#[test]
fn a_bent_axis_is_straightened_by_the_curve() {
    // Property: a raw y that flattens toward the edges is fixed by stage B, so the
    // dots land closer than stage A alone puts them.
    let bent = |target: [f32; 2]| [target[0] * 0.5, (target[1] * 2.0).tanh() * 0.3];
    let dots = samples(bent);
    let fit = gaze_fit::fit(&dots, FULL_SCALE).expect("fit");

    let worst = |f: &dyn Fn([f32; 2]) -> [f32; 2]| {
        dots.iter()
            .map(|dot| miss_deg(f(dot.raw), dot.target))
            .fold(0.0, f32::max)
    };
    let both = worst(&|raw| through(&fit, raw));
    let stage_a = worst(&|raw| fit.stage_a.apply(raw));

    assert!(both < 0.5, "{both}");
    assert!(both < stage_a, "{both} vs {stage_a}");
}

#[test]
fn a_dot_looked_away_from_is_dropped() {
    // Property: one dot whose gaze was somewhere else doesn't pull the fit; it is
    // left out and the rest still land.
    let mut dots = samples(camera);
    dots[3].raw = camera([-0.5, -0.5]);

    let fit = gaze_fit::fit(&dots, FULL_SCALE).expect("fit");

    assert_eq!(fit.stage_a.dots_used, 12);
    assert_eq!(fit.stage_a.dots_total, 13);

    // The dropped dot doesn't widen how far the squares bend.
    let reach = [0, 1].map(|a| {
        dots.iter()
            .enumerate()
            .filter(|(i, _)| *i != 3)
            .map(|(_, dot)| ((dot.raw[a] - fit.stage_a.mean[a]) / fit.stage_a.scale[a]).abs())
            .fold(0.0, f32::max)
    });
    for a in 0..2 {
        assert!(
            (fit.stage_a.reach[a] - reach[a]).abs() < 1e-5,
            "{:?} vs {reach:?}",
            fit.stage_a.reach
        );
    }
    for dot in dots
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 3)
        .map(|(_, d)| d)
    {
        assert!(miss_deg(through(&fit, dot.raw), dot.target) < 0.3);
    }
}

#[test]
fn too_few_dots_or_no_movement_fail() {
    // Property: a fit needs enough dots that moved the eye.
    assert!(gaze_fit::fit(&samples(camera)[..5], FULL_SCALE).is_err());
    assert!(gaze_fit::fit(&samples(|_| [0.1, 0.2]), FULL_SCALE).is_err());
}

#[test]
fn a_row_that_bends_with_x_is_taken_by_the_second_order() {
    // Property: a raw y that rises toward the sides (the rows bend) depends on x,
    // which no per-axis curve can take back; the second-order terms do, and the
    // four-term fit leaves the corners off.
    let arc = |target: [f32; 2]| {
        let [x, y] = target;
        [x * 0.5, y * 0.4 + 0.1 * x * x]
    };
    let dots = samples(arc);
    let worst = |fit: &EyeFit| {
        dots.iter()
            .map(|dot| miss_deg(through(fit, dot.raw), dot.target))
            .fold(0.0, f32::max)
    };

    let second = gaze_fit::fit(&dots, FULL_SCALE).expect("fit");
    let first = gaze_fit::fit_with(&dots, FULL_SCALE, false).expect("fit");

    assert!(worst(&second) < 0.3, "{}", worst(&second));
    assert!(worst(&first) > 1.0, "{}", worst(&first));
    assert!(second.stage_a.y2[0].abs() > 0.01, "{:?}", second.stage_a.y2);
}

#[test]
fn a_few_dots_keep_the_four_terms() {
    // Property: below the dots the second-order terms need, stage A fits the four
    // terms alone.
    let dots = &samples(camera)[..gaze_fit::MIN_SECOND_ORDER_DOTS - 1];
    let fit = gaze_fit::fit(dots, FULL_SCALE).expect("fit");

    assert_eq!(fit.stage_a.x2, [0.0; 3]);
    assert_eq!(fit.stage_a.y2, [0.0; 3]);
}

#[test]
fn a_fit_saved_before_the_second_order_reads_as_four_terms() {
    // Property: a file without the second-order fields loads with them at 0, so
    // the gaze comes out as it did before.
    let saved = r#"{"mean":[0.1,0.2],"scale":[0.5,0.5],"x":[1.0,0.2,0.1,0.0],"y":[0.0,1.0,0.0,0.3],
        "rmsDeg":1.0,"dotsUsed":13,"dotsTotal":13}"#;
    let fit: GazeFit = serde_json::from_str(saved).expect("parse");
    let [x, y] = [(0.4 - 0.1) / 0.5, (-0.1 - 0.2) / 0.5];
    let got = fit.apply([0.4, -0.1]);

    assert_eq!(fit.x2, [0.0; 3]);
    assert_eq!(fit.reach, [0.0; 2]);
    assert!(
        (got[0] - (x + 0.2 * y + 0.1 * x * y)).abs() < 1e-6,
        "{got:?}"
    );
    assert!((got[1] - (y + 0.3)).abs() < 1e-6, "{got:?}");
}

#[test]
fn past_the_dots_the_second_order_terms_hold() {
    // Property: the squares see the gaze held inside the dots' reach, so past it
    // the correction goes on straight instead of curving away.
    let fit = GazeFit {
        x: [1.0, 0.0, 0.0, 0.0],
        x2: [1.0, 0.0, 0.0],
        reach: [1.0, 1.0],
        ..GazeFit::default()
    };

    assert_eq!(fit.apply([0.5, 0.0])[0], 0.75);
    assert_eq!(fit.apply([3.0, 0.0])[0], 4.0);
    assert_eq!(fit.apply([-3.0, 0.0])[0], -2.0);
    assert!(
        GazeFit {
            reach: [-1.0, 1.0],
            ..GazeFit::default()
        }
        .normalized()
        .is_none()
    );
}

#[test]
fn the_default_fit_changes_nothing_and_a_broken_one_is_dropped() {
    // Property: the default correction is the identity; NaNs or a zero scale make
    // a fit from a file count as none.
    assert_eq!(GazeFit::default().apply([0.3, -0.2]), [0.3, -0.2]);
    assert!(
        GazeFit {
            scale: [0.0, 1.0],
            ..GazeFit::default()
        }
        .normalized()
        .is_none()
    );
    assert!(
        GazeFit {
            x: [f32::NAN, 0.0, 0.0, 0.0],
            ..GazeFit::default()
        }
        .normalized()
        .is_none()
    );
}

fn unfiltered(layout: &Layout) -> Calibration {
    let mut calibration = Calibration::default();
    calibration.global.filter_defaults = FilterSettings {
        mode: FilterMode::None,
        tuning: FilterTuning::Strength { value: 0.5 },
    };

    calibration.resolve(layout)
}

#[test]
fn the_engine_corrects_the_gaze_before_the_center() {
    // Property: with a fit on the left eye, its outputs show the source's raw gaze
    // and the corrected one, and center and map work on the corrected one. The
    // right eye, without a fit, is left as it is.
    let layout = Layout::embedded();
    let mut calibration = unfiltered(&layout);
    let fit = GazeFit {
        x: [0.0, 1.0, 0.0, 0.0],
        y: [-1.0, 0.0, 0.0, 0.1],
        ..GazeFit::default()
    };
    let left = calibration
        .items
        .get_mut("gaze")
        .and_then(|item| item.sides.get_mut("left"))
        .expect("left");
    left.gaze_fit = Some(fit);
    left.axes.get_mut("x").expect("x").center = 0.05;

    let mut engine = Engine::new(&layout);
    let mut frame = RawFrame::new();
    for side in ["left", "right"] {
        frame.set("gaze", side, "x", 0.2);
        frame.set("gaze", side, "y", 0.4);
    }
    engine.ingest(&frame, 0.0, &calibration);
    let out = engine.tick(0.0, &calibration);
    let get = |side: &str, axis: &str| *out.get(&AxisKey::new("gaze", side, axis)).expect("axis");

    let (x, y) = (get("left", "x"), get("left", "y"));
    assert_eq!((x.raw, y.raw), (0.2, 0.4));
    assert!((x.corrected - 0.4).abs() < 1e-6 && (y.corrected + 0.1).abs() < 1e-6);
    assert!((x.centered - 0.35).abs() < 1e-6);

    let right = get("right", "x");
    assert_eq!((right.raw, right.corrected), (0.2, 0.2));

    // A frame with only y uses the x before it.
    let mut only_y = RawFrame::new();
    only_y.set("gaze", "left", "y", 0.0);
    engine.ingest(&only_y, 0.1, &calibration);
    let out = engine.tick(0.1, &calibration);
    let y = out.get(&AxisKey::new("gaze", "left", "y")).expect("y");
    assert!((y.corrected + 0.1).abs() < 1e-6, "{}", y.corrected);
}

/// Outputs of one tick: each eye's raw gaze and lid.
fn tick_outputs(gaze: [[f32; 2]; 2], lid: [f32; 2]) -> Outputs {
    let mut entries = Vec::new();

    for (side, (g, l)) in ["left", "right"].iter().zip(gaze.iter().zip(lid)) {
        for (axis, value) in ["x", "y"].iter().zip(g) {
            entries.push((
                AxisKey::new("gaze", side, axis),
                AxisOutput {
                    raw: *value,
                    corrected: *value,
                    ..AxisOutput::default()
                },
            ));
        }
        entries.push((
            AxisKey::new("eyelid", side, "openness"),
            AxisOutput {
                raw: l,
                ..AxisOutput::default()
            },
        ));
    }

    // Entries of one item must be adjacent.
    entries.sort_by(|a, b| a.0.item.cmp(&b.0.item));

    Outputs::from_entries(entries)
}

/// Runs a dots job over the grid, with `look(target, t)` as each eye's raw gaze.
fn run_dots(
    look: impl Fn(usize, [f32; 2], f64) -> Option<[f32; 2]>,
    lid: impl Fn(f64) -> f32,
) -> JobStep {
    let layout = Layout::embedded();
    let calibration = unfiltered(&layout);
    let item = layout.item("gaze").expect("gaze").clone();
    let targets = grid();
    let windows: Vec<DotWindow> = targets
        .iter()
        .enumerate()
        .map(|(i, &target)| DotWindow {
            from: i as f64 * 2.0 + 1.5,
            to: i as f64 * 2.0 + 2.0,
            targets: [target, target],
        })
        .collect();
    let mut job = Job::start_dots(&item, &calibration.items["gaze"], windows, FULL_SCALE, 0.0)
        .expect("start");

    for k in 0..10_000 {
        let t = f64::from(k) / 60.0;
        let index = ((t / 2.0) as usize).min(targets.len() - 1);
        let gaze = [0, 1].map(|eye| look(eye, targets[index], t).unwrap_or([f32::NAN; 2]));

        match job.advance(t, &tick_outputs(gaze, [lid(t); 2])) {
            JobStep::Running(status) => {
                assert_eq!(status.kind, JobKind::GazeDots);
                assert!(status.vr);
            }
            step => return step,
        }
    }

    panic!("the job never ended");
}

#[test]
fn the_dots_job_fits_both_eyes_and_skips_blinks() {
    // Property: the job turns each eye's capture windows into a fit, a graph map
    // with no center and a lid model; blink frames with a wild gaze change nothing.
    let blinking = |t: f64| (t * 60.0) as u32 % 10 == 0;
    let step = run_dots(
        |eye, target, t| {
            let raw = camera(target);

            Some(if blinking(t) {
                [raw[0] + 0.5, raw[1] - 0.5]
            } else {
                [raw[0] + eye as f32 * 0.01, raw[1]]
            })
        },
        |t| if blinking(t) { 0.05 } else { 0.3 },
    );

    let JobStep::Done(result) = step else {
        panic!("{step:?}");
    };
    for side in ["left", "right"] {
        let calib = &result.calib.sides[side];
        let fit = calib.gaze_fit.expect("fit");

        assert_eq!(calib.mode, MapMode::Graph);
        assert_eq!(calib.axes["x"].center, 0.0);
        assert!(!calib.axes["x"].symmetric);
        assert!(fit.rms_deg < 0.3, "{side}: {}", fit.rms_deg);
        assert_eq!(fit.dots_used, 13);
    }
}

#[test]
fn the_dots_job_keeps_a_missing_eye() {
    // Property: with only the left camera, the left eye is fitted and the right
    // keeps its calibration.
    let step = run_dots(|eye, target, _| (eye == 0).then(|| camera(target)), |_| 0.3);

    let JobStep::Done(result) = step else {
        panic!("{step:?}");
    };
    assert!(result.calib.sides["left"].gaze_fit.is_some());
    assert!(result.calib.sides["right"].gaze_fit.is_none());
    assert_eq!(result.calib.sides["right"].mode, MapMode::Simple);
}

#[test]
fn the_dots_job_fails_when_the_eye_never_moves() {
    // Property: an eye that stared at one spot can't be fitted, and with no other
    // eye the job fails and says why.
    let step = run_dots(|eye, _, _| (eye == 0).then_some([0.1, 0.1]), |_| 0.3);

    let JobStep::Failed { message } = step else {
        panic!("{step:?}");
    };
    assert!(message.contains("left"), "{message}");
}

#[test]
fn a_look_around_replaces_a_dot_fit() {
    // Property: a look-around measures the raw gaze, so it drops the dot fit and
    // the side goes back to the range map.
    let layout = Layout::embedded();
    let mut calibration = unfiltered(&layout);
    calibration.global.auto_calibrate_sec = 10.0;
    let left = calibration
        .items
        .get_mut("gaze")
        .expect("gaze")
        .sides
        .get_mut("left")
        .expect("left");
    left.gaze_fit = Some(GazeFit::default());
    left.mode = MapMode::Graph;

    let item = layout.item("gaze").expect("gaze").clone();
    let mut job = Job::start(
        JobKind::LookAround,
        &item,
        &calibration.items["gaze"],
        &calibration.global,
        0.0,
    )
    .expect("start");

    for k in 0.. {
        let t = f64::from(k) / 60.0;
        let v = (t * 2.0).sin() as f32 * 0.3;

        if let JobStep::Done(result) = job.advance(t, &tick_outputs([[v, v]; 2], [0.3; 2])) {
            let left = &result.calib.sides["left"];

            assert!(left.gaze_fit.is_none());
            assert_eq!(left.mode, MapMode::Simple);
            break;
        }
    }
}

#[test]
fn the_auto_sequence_chains_its_steps_and_applies_once() {
    // Property: recenter, look-around, dots, recenter and check run one after
    // another as one job, each from the moment it is confirmed; it reports each step,
    // the dots fit what it learned, the last recenter centers the gaze under that fit,
    // and the check measures the result, center included.
    let layout = Layout::embedded();
    let calibration = unfiltered(&layout);
    let item = layout.item("gaze").expect("gaze").clone();
    let base = calibration.items["gaze"].clone();
    let targets = grid();

    // Each step is built from 0 and moves to its confirmation.
    let checks = [
        [0.5, 0.3],
        [-0.5, 0.3],
        [0.3, -0.4],
        [-0.3, -0.4],
        [0.0, 0.0],
    ];
    let check_windows: Vec<DotWindow> = checks
        .iter()
        .enumerate()
        .map(|(i, &target)| DotWindow {
            from: i as f64 * 2.0 + 1.5,
            to: i as f64 * 2.0 + 2.0,
            targets: [target, target],
        })
        .collect();
    let windows: Vec<DotWindow> = targets
        .iter()
        .enumerate()
        .map(|(i, &target)| DotWindow {
            from: i as f64 * 2.0 + 1.5,
            to: i as f64 * 2.0 + 2.0,
            targets: [target, target],
        })
        .collect();
    let steps = vec![
        Job::start_recenter(&item, &base, 1.0, 0.0).expect("recenter"),
        Job::start(
            JobKind::LookAround,
            &item,
            &base,
            &{
                let mut global = calibration.global.clone();
                global.auto_calibrate_sec = 10.0;
                global
            },
            0.0,
        )
        .expect("look around"),
        Job::start_dots(&item, &base, windows, FULL_SCALE, 0.0).expect("dots"),
        Job::start_recenter(&item, &base, 2.0, 0.0).expect("recenter"),
        Job::start_check(&item, &base, check_windows, FULL_SCALE, 0.0).expect("check"),
    ];
    let context = RunContext {
        started_unix_ms: Some(1),
        model: Some("etvrLeap".to_owned()),
        eye_positions: None,
    };
    let mut job = Job::start_sequence(JobKind::GazeAuto, steps, 0.0)
        .expect("sequence")
        .with_run_context(context.clone());

    // Where the eye looks, by step and seconds into it: around during the look-around,
    // the grid's dots, a little right of the middle for the last recenter, then the
    // check dots. While a step waits it looks far off, which must not count.
    let look = |step: StepAt, t: f64| -> [f32; 2] {
        let Some(from) = step.started else {
            return [-0.9, 0.9];
        };
        let t = t - from;

        match step.index {
            0 => [0.0, 0.0],
            1 => {
                let a = t as f32 * 2.0;
                [a.cos() * 0.8, a.sin() * 0.6]
            }
            2 => targets[((t / 2.0) as usize).min(targets.len() - 1)],
            3 => [0.1, 0.0],
            _ => checks[((t / 2.0) as usize).min(checks.len() - 1)],
        }
    };

    let mut stages = Vec::new();
    let mut waited = 0;
    for k in 0..10_000 {
        let t = f64::from(k) / 60.0;

        // Each step is read for a second before it is confirmed.
        if job.step().expect("steps").started.is_none() {
            waited += 1;
            if waited > 60 {
                assert!(job.confirm(t));
                waited = 0;
            }
        }

        let at = look(job.step().expect("steps"), t);
        let raw = camera(at);
        // A lid that opens more looking up, so there is a model to learn.
        let lid = 0.3 + 0.05 * at[1];

        match job.advance(t, &tick_outputs([raw, raw], [lid, lid])) {
            JobStep::Running(status) => {
                assert_eq!(status.kind, JobKind::GazeAuto);

                let stage = status.stage.expect("a step, also while it waits");
                if stages.last() != Some(&(stage.kind, status.waiting)) {
                    stages.push((stage.kind, status.waiting));
                }
                assert_eq!(stage.count, 5);
            }
            JobStep::Done(result) => {
                assert_eq!(result.kind, JobKind::GazeAuto);
                assert_eq!(
                    stages,
                    [
                        JobKind::Recenter,
                        JobKind::LookAround,
                        JobKind::GazeDots,
                        JobKind::Recenter,
                        JobKind::GazeCheck
                    ]
                    .map(|kind| [(kind, true), (kind, false)])
                    .concat()
                );

                let left = &result.calib.sides["left"];
                let fit = left.gaze_fit.expect("fit");
                assert_eq!(left.mode, MapMode::Graph);
                assert!(fit.rms_deg < 0.3, "{}", fit.rms_deg);
                assert!(left.lid_by_gaze.is_some());

                // The last recenter: what the fit makes of the eye looking at 0.1.
                let center = left.axes["x"].center;
                assert!((center - 0.1).abs() < 0.01, "{center}");
                assert!(left.axes["y"].center.abs() < 0.01);

                // The check: that center moved every dot 0.1 left, which is 3°.
                let check = left.gaze_check.as_ref().expect("check");
                assert_eq!(check.dots.len(), 5);
                assert!((check.median_deg - 3.0).abs() < 0.3, "{}", check.median_deg);
                for dot in &check.dots {
                    assert!((dot.target[0] - dot.got[0] - 0.1).abs() < 0.01, "{dot:?}");
                }

                // The run record holds the dots, the check and the last fit, under
                // the sequence's context.
                let run = result.gaze_run.expect("run");
                assert_eq!(run.context, context);
                let eye = run
                    .eyes
                    .iter()
                    .find(|eye| eye.side == "left")
                    .expect("left");
                assert_eq!(eye.dots.len(), 13);
                assert_eq!(eye.check.len(), 5);
                assert_eq!(eye.fit, Some(fit));
                assert!((eye.center[0] - center).abs() < 1e-6);
                for (record, target) in eye.dots.iter().zip(&targets) {
                    assert_eq!(record.target, *target);
                    let raw = record.raw.expect("raw");
                    let expected = camera(*target);
                    assert!(
                        (raw[0] - expected[0]).abs() < 1e-4 && (raw[1] - expected[1]).abs() < 1e-4
                    );
                }
                return;
            }
            JobStep::Failed { message } => panic!("{message}"),
        }
    }

    panic!("the sequence never ended");
}

#[test]
fn a_dot_fit_or_a_look_around_drops_an_old_check() {
    // Property: a stored check belongs to the calibration it measured, so a new
    // dot fit or look-around removes it; a broken one from a file is dropped.
    let check = GazeCheck {
        median_deg: 1.0,
        max_deg: 2.0,
        dots: Vec::new(),
    };
    assert!(
        GazeCheck {
            median_deg: f32::NAN,
            ..check.clone()
        }
        .normalized()
        .is_none()
    );

    let JobStep::Done(result) = run_dots(|_, target, _| Some(camera(target)), |_| 0.3) else {
        panic!("dots");
    };
    assert!(result.calib.sides["left"].gaze_check.is_none());
}

#[test]
fn a_sequence_waits_with_its_first_step() {
    // Property: a new sequence waits with its first step named and its times standing
    // still, and that step runs its whole length from the confirmation.
    let layout = Layout::embedded();
    let calibration = unfiltered(&layout);
    let item = layout.item("gaze").expect("gaze").clone();
    let base = calibration.items["gaze"].clone();
    let steps = vec![Job::start_recenter(&item, &base, 2.0, 0.0).expect("recenter")];
    let mut job = Job::start_sequence(JobKind::GazeAuto, steps, 5.0).expect("sequence");
    let outputs = tick_outputs([[0.0; 2]; 2], [0.3; 2]);

    for t in [5.0, 60.0] {
        let JobStep::Running(waiting) = job.advance(t, &outputs) else {
            panic!("not running");
        };
        assert!(waiting.waiting);
        assert_eq!(waiting.remaining_ms, 2000);
        assert_eq!(waiting.stage.expect("stage").kind, JobKind::Recenter);
    }

    assert!(job.confirm(60.0));
    let JobStep::Running(running) = job.advance(60.5, &outputs) else {
        panic!("not running");
    };
    assert!(!running.waiting);
    assert_eq!(running.phase, JobPhase::Countdown);
    assert_eq!(running.remaining_ms, 1500);
}

/// A dot fit's curve that doesn't pass through 0, shaped like a saved one: the
/// middle row of dots sits at 0.12 in, so 0 in reads about -0.07.
fn offset_curve() -> Vec<Point> {
    [
        (-1.0, -0.93),
        (-0.86, -0.8),
        (-0.39, -0.39),
        (0.12, 0.03),
        (0.46, 0.45),
        (0.77, 0.86),
        (1.0, 1.0),
    ]
    .iter()
    .map(|&(x, y)| Point::new(x, y))
    .collect()
}

#[test]
fn centered_for_undoes_the_map() {
    // Property: the centered value it gives maps back to the output asked for, in
    // both modes; a flat stretch gives its middle, and an output out of reach the
    // nearest end.
    let graph = AxisParams {
        curve: offset_curve(),
        ..AxisParams::default_for(Domain::Signed)
    };
    for goal in [-0.5, 0.0, 0.03, 0.4] {
        let x = graph.centered_for(Domain::Signed, MapMode::Graph, goal);
        let back = graph.evaluate(Domain::Signed, MapMode::Graph, x);

        assert!((back - goal).abs() < 1e-4, "{goal}: {x} -> {back}");
    }

    let flat = AxisParams {
        curve: [(-1.0, -1.0), (-0.2, 0.0), (0.4, 0.0), (1.0, 1.0)]
            .iter()
            .map(|&(x, y)| Point::new(x, y))
            .collect(),
        ..AxisParams::default_for(Domain::Signed)
    };
    let middle = flat.centered_for(Domain::Signed, MapMode::Graph, 0.0);
    assert!((middle - 0.1).abs() < 1e-3, "{middle}");
    assert!((flat.centered_for(Domain::Signed, MapMode::Graph, 2.0) - 1.0).abs() < 1e-3);

    let simple = AxisParams {
        range: [-0.5, 0.25],
        ..AxisParams::default_for(Domain::Signed)
    };
    for goal in [-0.6, 0.0, 0.8] {
        let x = simple.centered_for(Domain::Signed, MapMode::Simple, goal);

        assert!((simple.evaluate(Domain::Signed, MapMode::Simple, x) - goal).abs() < 1e-6);
    }
}

/// Runs a gaze recenter on a dot-fitted side with [`offset_curve`] on both axes,
/// both eyes looking at `raw`, and returns what each eye's gaze then reads there.
fn recenter_through_offset_curve(raw: [f32; 2], straight: Option<[[f32; 2]; 2]>) -> [[f32; 2]; 2] {
    recenter_on_offset_curve(raw, straight).0
}

/// [`recenter_through_offset_curve`], with the run record the recenter left.
fn recenter_on_offset_curve(
    raw: [f32; 2],
    straight: Option<[[f32; 2]; 2]>,
) -> ([[f32; 2]; 2], Option<GazeRun>) {
    let layout = Layout::embedded();
    let mut calibration = unfiltered(&layout);
    let item = layout.item("gaze").expect("gaze").clone();

    for side in ["left", "right"] {
        let side = calibration
            .items
            .get_mut("gaze")
            .and_then(|item| item.sides.get_mut(side))
            .expect("side");

        side.gaze_fit = Some(GazeFit::default());
        side.mode = MapMode::Graph;
        for axis in ["x", "y"] {
            let params = side.axes.get_mut(axis).expect("axis");
            params.center = 0.0;
            params.curve = offset_curve();

            // As a dot fit leaves it: a symmetric curve would be mirrored over.
            params.symmetric = false;
        }
    }

    let job = Job::start_recenter(&item, &calibration.items["gaze"], 1.0, 0.0).expect("start");
    let mut job = match straight {
        Some(targets) => job.with_straight_ahead(targets, FULL_SCALE),
        None => job,
    };

    for k in 0.. {
        let t = f64::from(k) / 60.0;

        match job.advance(t, &tick_outputs([raw; 2], [0.3; 2])) {
            JobStep::Running(_) => {}
            JobStep::Done(result) => {
                let reads = ["left", "right"].map(|side| {
                    let side = &result.calib.sides[side];

                    [0, 1].map(|a| {
                        let params = &side.axes[["x", "y"][a]];

                        params.evaluate(Domain::Signed, side.mode, raw[a] - params.center)
                    })
                });

                return (reads, result.gaze_run);
            }
            JobStep::Failed { message } => panic!("{message}"),
        }
    }

    unreachable!()
}

#[test]
fn a_recenter_after_a_dot_fit_reads_where_each_eye_looks() {
    // Property: a recenter on a dot fit puts the gaze straight ahead on each eye's
    // own target through the curves, not on what the curves give at 0. That gap
    // was the steady offset to the lower left after every recenter.
    let raw = [0.19, 0.065];
    let straight = [[0.032, 0.0], [-0.032, 0.0]];

    let read = recenter_through_offset_curve(raw, Some(straight));
    for (eye, target) in read.iter().zip(straight) {
        for a in 0..2 {
            assert!((eye[a] - target[a]).abs() < 1e-3, "{read:?}");
        }
    }

    // Without eye positions both eyes read 0 there.
    let read = recenter_through_offset_curve(raw, None);
    assert!(
        read.iter().flatten().all(|value| value.abs() < 1e-3),
        "{read:?}"
    );
}

#[test]
fn a_fast_recenter_in_vr_records_its_dot() {
    // Property: a recenter that knows where each eye looks keeps, per eye, one dot
    // with that target and the median raw gaze of the window it centered on, and
    // the center it left. Without eye positions there is no record.
    let raw = [0.19, 0.065];
    let straight = [[0.032, 0.0], [-0.032, 0.0]];

    let (_, run) = recenter_on_offset_curve(raw, Some(straight));
    let run = run.expect("a run record");
    assert_eq!(run.full_scale_deg, FULL_SCALE);
    assert_eq!(run.eyes.len(), 2);
    for (eye, target) in run.eyes.iter().zip(straight) {
        assert!(eye.dots.is_empty() && eye.recenter.is_empty());

        let [dot] = eye.fast_recenter.as_slice() else {
            panic!("one dot: {:?}", eye.fast_recenter)
        };
        assert_eq!(dot.target, target);
        assert_eq!(dot.raw, Some(raw));
        // About the 1 s window at 60 ticks a second.
        assert!((55..=62).contains(&dot.samples), "{}", dot.samples);
        assert!(
            eye.center.iter().all(|c| c.abs() > 1e-3),
            "{:?}",
            eye.center
        );
    }

    let (_, run) = recenter_on_offset_curve(raw, None);
    assert!(run.is_none());
}

#[test]
fn a_dots_job_records_each_dot() {
    // Property: the run record keeps, per eye and dot, the target, the median raw
    // gaze the fit used, the spread, the counts and the lid; blinks are counted but
    // not kept, and an eye that sent nothing has no entry.
    let JobStep::Done(result) = run_dots(
        |eye, target, _| (eye == 0).then(|| camera(target)),
        // A blink in the first dot's capture window.
        |t| if (1.6..1.7).contains(&t) { 0.05 } else { 0.3 },
    ) else {
        panic!("dots");
    };

    let run = result.gaze_run.expect("run");
    assert_eq!(run.full_scale_deg, FULL_SCALE);
    assert_eq!(run.eyes.len(), 1);

    let eye = &run.eyes[0];
    assert_eq!(eye.side, "left");
    assert!(eye.check.is_empty());
    assert!(eye.fit.is_some() && eye.curves.is_some());

    let first = eye.dots[0];
    assert!(first.kept < first.samples, "{first:?}");
    assert_eq!(first.lid, Some(0.3));
    assert!(first.iqr.iter().all(|&spread| spread < 1e-6));
    for (record, target) in eye.dots.iter().zip(grid()) {
        assert_eq!(record.raw, Some(camera(target)));
    }
}

#[test]
fn a_precise_recenter_moves_the_center_by_the_mean_miss() {
    // Property: under a dot fit's curves, the center moves by the mean of the dots'
    // offsets, so a gaze shifted since the fit reads on target again; the fit and
    // the curves stay. An eye with too few usable dots keeps its center, with a
    // note, and the record keeps the dots.
    let layout = Layout::embedded();
    let mut calibration = unfiltered(&layout);
    let item = layout.item("gaze").expect("gaze").clone();

    for side in ["left", "right"] {
        let side = calibration
            .items
            .get_mut("gaze")
            .and_then(|item| item.sides.get_mut(side))
            .expect("side");

        side.gaze_fit = Some(GazeFit::default());
        side.mode = MapMode::Graph;
        for axis in ["x", "y"] {
            let params = side.axes.get_mut(axis).expect("axis");
            params.center = 0.0;
            params.curve = offset_curve();
            params.symmetric = false;
        }
    }
    let base = calibration.items["gaze"].clone();
    let params = base.sides["left"].axes["x"].clone();

    // The centre and the four half-way corners, 2.5 s apart.
    let targets = [
        [0.03, 0.0],
        [0.45, 0.3],
        [0.45, -0.3],
        [-0.39, -0.3],
        [-0.39, 0.3],
    ];
    let windows: Vec<DotWindow> = targets
        .iter()
        .enumerate()
        .map(|(i, &target)| DotWindow {
            from: i as f64 * 2.5 + 1.7,
            to: i as f64 * 2.5 + 2.5,
            targets: [target, target],
        })
        .collect();
    let mut job =
        Job::start_precise_recenter(&item, &base, windows, FULL_SCALE, 0.0).expect("start");

    // The left eye reads where the curves need it, moved by a shift; the right eye
    // only sends the first two dots.
    let shift = [0.07, -0.04];
    let raw_at = |target: [f32; 2]| {
        [0, 1].map(|a| params.centered_for(Domain::Signed, MapMode::Graph, target[a]) + shift[a])
    };

    for k in 0.. {
        let t = f64::from(k) / 60.0;
        let index = ((t / 2.5) as usize).min(targets.len() - 1);
        let left = raw_at(targets[index]);
        let right = if index < 2 {
            raw_at(targets[index])
        } else {
            [f32::NAN; 2]
        };

        match job.advance(t, &tick_outputs([left, right], [0.3; 2])) {
            JobStep::Running(_) => {}
            JobStep::Done(result) => {
                let left = &result.calib.sides["left"];
                for (a, axis) in ["x", "y"].iter().enumerate() {
                    let center = left.axes[*axis].center;
                    assert!((center - shift[a]).abs() < 1e-3, "{axis}: {center}");
                    assert_eq!(left.axes[*axis].curve, offset_curve());
                }
                assert_eq!(left.gaze_fit, Some(GazeFit::default()));

                assert_eq!(result.calib.sides["right"].axes["x"].center, 0.0);
                assert!(
                    result.notes.iter().any(|note| note.contains("right")),
                    "{:?}",
                    result.notes
                );

                let run = result.gaze_run.expect("run");
                let eye = run
                    .eyes
                    .iter()
                    .find(|eye| eye.side == "left")
                    .expect("left");
                assert_eq!(eye.recenter.len(), 5);
                assert!(eye.dots.is_empty() && eye.check.is_empty());
                return;
            }
            JobStep::Failed { message } => panic!("{message}"),
        }
    }
}
