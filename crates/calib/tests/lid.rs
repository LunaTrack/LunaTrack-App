//! The eyelid open level that follows the gaze: fitting, applying and learning it.

use calib::lid::{BLINK_SHARE, GAZE_LIMIT, MIN_FIT_SAMPLES, fit, model_gaze, rescale};
use calib::{
    AxisKey, AxisParams, Calibration, Domain, Engine, FilterMode, FilterSettings, FilterTuning,
    Job, JobKind, JobStep, Layout, LidByGaze, MapMode, Point, RawFrame,
};

/// A lid that is 0.3 open straight ahead and follows `model`.
fn open_lid(model: &LidByGaze, gaze: [f32; 2]) -> f32 {
    0.3 * model.factor(gaze)
}

/// The largest gap between two models' factors over gaze points with y at or above
/// `lowest`.
fn factor_gap(a: &LidByGaze, b: &LidByGaze, lowest: f32) -> f32 {
    gazes(200)
        .into_iter()
        .filter(|gaze| gaze[1] >= lowest)
        .map(|gaze| (a.factor(gaze) - b.factor(gaze)).abs())
        .fold(0.0, f32::max)
}

/// Gaze points that cover the whole ±1 square, in a fixed pseudo-random order.
fn gazes(count: usize) -> Vec<[f32; 2]> {
    (0..count)
        .map(|k| {
            let a = (k as f32 * 0.618_034).fract() * 2.0 - 1.0;
            let b = (k as f32 * 0.414_214).fract() * 2.0 - 1.0;

            [a, b]
        })
        .collect()
}

#[test]
fn the_fit_finds_the_model_and_skips_blinks() {
    // Property: open-eye samples give back the open level they were made with, over
    // the gaze the samples covered, and blinks mixed in don't pull it off.
    let truth = LidByGaze {
        up: 0.3,
        down: Some(0.4),
        side: 0.05,
        ..Default::default()
    };
    let mut samples: Vec<(f32, [f32; 2])> = gazes(400)
        .into_iter()
        .map(|gaze| (open_lid(&truth, gaze), gaze))
        .collect();

    // A blink every tenth sample, with whatever the pupil seemed to do.
    for k in (0..samples.len()).step_by(10) {
        samples[k] = (0.02, [0.0, 1.0]);
    }

    let found = fit(&samples).expect("a fit");
    let reach = found.down_reach.expect("a reach");

    assert!(reach < -0.8, "{found:?}");
    assert!(factor_gap(&found, &truth, reach) < 0.02, "{found:?}");
    assert!((found.side - truth.side).abs() < 0.02, "{found:?}");
}

#[test]
fn the_fit_finds_a_steeper_slope_down() {
    // Property: a lid that drops twice as fast looking down as it rises looking up
    // gives two slopes (LEAP: about 0.22 up and 0.52 down).
    let truth = LidByGaze {
        up: 0.22,
        down: Some(0.52),
        ..Default::default()
    };
    // Down to -0.7 only: further down this lid falls under the blink share of the
    // median and is dropped, as a blink would be.
    let samples: Vec<(f32, [f32; 2])> = gazes(400)
        .into_iter()
        .map(|[x, y]| [x, y * 0.85 + 0.15])
        .map(|gaze| (open_lid(&truth, gaze), gaze))
        .collect();

    let found = fit(&samples).expect("a fit");

    assert!(factor_gap(&found, &truth, -0.65) < 0.02, "{found:?}");
    assert!(
        (found.factor([0.0, -0.6]) - 0.688).abs() < 0.02,
        "{found:?}"
    );
    assert!((found.factor([0.0, 0.6]) - 1.132).abs() < 0.02, "{found:?}");
}

#[test]
fn the_balance_keeps_a_few_samples_looking_down() {
    // Property: a look-around spends most of its time straight ahead. Twenty samples
    // at the lowest dot among four hundred near the middle still set the down slope;
    // without the balance the ridge would pull it most of the way to 0.
    let truth = LidByGaze {
        up: 0.22,
        down: Some(0.52),
        ..Default::default()
    };
    let samples: Vec<(f32, [f32; 2])> = gazes(400)
        .into_iter()
        .map(|[x, y]| [x, y.abs() * 0.3])
        .chain((0..20).map(|k| [k as f32 / 10.0 - 1.0, -0.6]))
        .map(|gaze| (open_lid(&truth, gaze), gaze))
        .collect();

    let found = fit(&samples).expect("a fit");

    assert!(
        (found.factor([0.0, -0.6]) - 0.688).abs() < 0.03,
        "{found:?}"
    );
}

#[test]
fn below_its_reach_the_factor_stays_flat() {
    // Property: past the lowest gaze the fit saw, the factor holds its value there,
    // so a gaze reading that keeps going down doesn't keep lowering the open level.
    let model = LidByGaze {
        up: 0.22,
        down: Some(0.52),
        down_reach: Some(-0.6),
        ..Default::default()
    };

    assert_eq!(model.factor([0.0, -0.97]), model.factor([0.0, -0.6]));
    assert!(model.factor([0.0, -0.3]) > model.factor([0.0, -0.6]));
    assert!(model.factor([0.0, 0.9]) > model.factor([0.0, 0.6]));
}

#[test]
fn an_old_model_uses_its_up_slope_both_ways() {
    // Property: a model saved before the split has no down slope and no reach; it
    // reads as before, with the up slope serving both halves.
    let old: LidByGaze =
        serde_json::from_str(r#"{"up": 0.2, "upSquared": 0.05, "side": -0.02}"#).expect("old");

    assert_eq!(old.down, None);
    assert_eq!(old.down_reach, None);
    assert!((old.factor([0.0, -1.0]) - (1.0 - 0.2 + 0.05)).abs() < 1e-6);
    assert!((old.factor([0.5, 1.0]) - (1.0 + 0.2 + 0.05 - 0.01)).abs() < 1e-6);
}

#[test]
fn too_few_open_samples_give_no_fit() {
    // Property: a fit needs enough open-eye samples; blinks don't count.
    let few: Vec<(f32, [f32; 2])> = gazes(MIN_FIT_SAMPLES - 1)
        .into_iter()
        .map(|gaze| (0.3, gaze))
        .collect();
    assert!(fit(&few).is_none());

    let mut blinky = few;
    blinky.extend(vec![(0.3 * BLINK_SHARE * 0.5, [0.0, 0.0]); 10]);
    assert!(fit(&blinky).is_none());
}

#[test]
fn coefficients_and_factor_stay_in_bounds() {
    // Property: wild coefficients are cut to their limits, a NaN becomes 0, and the
    // open level never collapses.
    let wild = LidByGaze {
        up: 5.0,
        up_squared: f32::NAN,
        side: -5.0,
        ..Default::default()
    }
    .normalized();

    assert_eq!(wild.up_squared, 0.0);
    assert!(wild.up <= 0.6 && wild.side >= -0.3);
    assert!(wild.factor([1.0, -1.0]) >= 0.3);
}

#[test]
fn rescale_moves_the_open_level() {
    // Property: a lid at the open level of this gaze lands on the open level
    // straight ahead, closed stays closed, and a factor of 1 changes nothing.
    let range = [0.05, 0.3];

    assert!((rescale(0.3 * 0.7, range, 0.7) - 0.3).abs() < 1e-6);
    assert!((rescale(0.05, range, 0.7) - 0.05).abs() < 1e-6);
    assert_eq!(rescale(0.2, range, 1.0), 0.2);
}

#[test]
fn rescale_never_flips_when_the_open_level_drops_to_closed() {
    // Property: a factor that puts the open level at or below closed would divide by
    // about 0 or flip the sign. The span is floored at 0.3 of the one straight ahead, so
    // the result stays finite, rises with the lid and never reads below closed for a
    // lid above it.
    let range = [0.39, 0.52];

    for factor in [0.75, 0.7, 0.5, 0.3] {
        let low = rescale(0.40, range, factor);
        let high = rescale(0.63, range, factor);

        assert!(low.is_finite() && high.is_finite(), "{factor}");
        assert!(low >= 0.39 && high > low, "{factor}: {low} {high}");
    }

    // Above the floor nothing changes: the open level here maps to open.
    assert!((rescale(0.52 * 0.9, range, 0.9) - 0.52).abs() < 1e-6);
}

/// The embedded layout's calibration, unfiltered, with the lids calibrated to
/// closed 0.05 and open 0.3, and the left eye's lid following `model`.
fn calibration(model: Option<LidByGaze>) -> Calibration {
    let layout = Layout::embedded();
    let mut calibration = Calibration::default();

    calibration.global.filter_defaults = FilterSettings {
        mode: FilterMode::None,
        tuning: FilterTuning::Strength { value: 0.5 },
    };
    let mut calibration = calibration.resolve(&layout);

    for side in ["left", "right"] {
        calibration
            .items
            .get_mut("eyelid")
            .and_then(|item| item.sides.get_mut(side))
            .and_then(|side| side.axes.get_mut("openness"))
            .expect("lid")
            .range = [0.05, 0.3];
    }

    calibration
        .items
        .get_mut("gaze")
        .and_then(|item| item.sides.get_mut("left"))
        .expect("gaze")
        .lid_by_gaze = model;

    calibration
}

/// A left-eye frame: gaze (when given) and lid.
fn left_eye(gaze: Option<[f32; 2]>, lid: f32) -> RawFrame {
    let mut frame = RawFrame::new();

    if let Some([x, y]) = gaze {
        frame.set("gaze", "left", "x", x);
        frame.set("gaze", "left", "y", y);
    }
    frame.set("eyelid", "left", "openness", lid);
    frame
}

/// The left lid's value after feeding `frames` one per 1/60 s.
fn left_lid(calibration: &Calibration, frames: &[RawFrame]) -> f32 {
    let mut engine = Engine::new(&Layout::embedded());
    let mut value = f32::NAN;

    for (k, frame) in frames.iter().enumerate() {
        let t = k as f64 / 60.0;

        engine.ingest(frame, t, calibration);
        value = engine
            .tick(t, calibration)
            .get(&AxisKey::new("eyelid", "left", "openness"))
            .expect("lid")
            .value;
    }

    value
}

#[test]
fn looking_down_is_not_closing() {
    // Property: an open eye looking down has a lower lid reading, which the gaze
    // model takes for open; without a model it reads as partly closed.
    let model = LidByGaze {
        up: 0.4,
        up_squared: 0.0,
        side: 0.0,
        ..Default::default()
    };
    let down = [0.0, -0.8];
    let frames = vec![left_eye(Some(down), open_lid(&model, down)); 5];

    let with_model = left_lid(&calibration(Some(model)), &frames);
    let without = left_lid(&calibration(None), &frames);

    assert!((with_model - 1.0).abs() < 1e-3, "{with_model}");
    assert!(without < 0.7, "{without}");
}

#[test]
fn a_closed_eye_keeps_the_gaze_it_had() {
    // Property: while the lid is closed its pupil's gaze is ignored, so an eye that
    // reopens looking down still reads as open.
    let model = LidByGaze {
        up: 0.4,
        up_squared: 0.0,
        side: 0.0,
        ..Default::default()
    };
    let down = [0.0, -0.8];
    let open = open_lid(&model, down);

    let mut frames = vec![left_eye(Some(down), open); 5];
    frames.extend(vec![left_eye(Some([0.0, 1.0]), 0.05); 5]);
    frames.push(left_eye(Some(down), open));

    let value = left_lid(&calibration(Some(model)), &frames);

    assert!((value - 1.0).abs() < 1e-3, "{value}");
}

#[test]
fn the_model_reads_the_gaze_before_the_curve() {
    // Property: a Graph curve that flattens doesn't stop the lid model, which reads the
    // gaze before the curve, so an eye looking past the curve's flat end still reads open.
    // Read through the curve, the gaze would stop at -0.5 and the lid read 0.89.
    let model = LidByGaze {
        up: 0.2,
        up_squared: 0.0,
        side: 0.0,
        ..Default::default()
    };
    let mut calibration = calibration(Some(model));

    let gaze = calibration
        .items
        .get_mut("gaze")
        .and_then(|item| item.sides.get_mut("left"))
        .expect("gaze");
    gaze.mode = MapMode::Graph;
    gaze.axes.get_mut("y").expect("y").curve = vec![
        Point { x: -1.0, y: -0.5 },
        Point { x: -0.5, y: -0.5 },
        Point { x: 0.5, y: 0.5 },
        Point { x: 1.0, y: 0.5 },
    ];

    let down = [0.0, -0.9];
    let frames = vec![left_eye(Some(down), open_lid(&model, down)); 5];
    let value = left_lid(&calibration, &frames);

    assert!((value - 1.0).abs() < 1e-3, "{value}");
}

#[test]
fn model_gaze_is_bounded() {
    // Property: the model's gaze goes on past ±1 up to its limit, and a NaN reads as
    // straight ahead.
    let params = AxisParams::default_for(Domain::Signed);

    assert_eq!(model_gaze(&params, -1.2), -1.2);
    assert_eq!(model_gaze(&params, 9.0), GAZE_LIMIT);
    assert_eq!(model_gaze(&params, f32::NAN), 0.0);
}

#[test]
fn a_relaxed_lid_far_down_keeps_the_last_trusted_gaze() {
    // Property: looking far down, a relaxed lid drops below the open-enough level and
    // hides the pupil, so the lid stage keeps the gaze it had and doesn't stretch the
    // correction with a gaze it can't trust. The lid then reads partly closed, not wide.
    let model = LidByGaze {
        up: 0.2,
        up_squared: -0.1,
        side: 0.0,
        ..Default::default()
    };
    let low = [0.0, -0.6];
    let far = [0.0, -1.2];

    let mut frames = vec![left_eye(Some(low), open_lid(&model, low)); 30];
    frames.extend(vec![left_eye(Some(far), 0.15); 30]);
    let value = left_lid(&calibration(Some(model)), &frames);

    // Corrected for the held gaze at `low`: (0.15 - closed) / (open(low) - closed).
    let expected = (0.15 - 0.05) / (open_lid(&model, low) - 0.05);
    assert!((value - expected).abs() < 1e-3, "{value} vs {expected}");
    assert!(value < 1.0);
}

#[test]
fn a_gaze_look_around_learns_the_lid_model() {
    // Property: a look-around on the gaze also learns how the left lid's open level
    // follows the gaze, in the new gaze units.
    let layout = Layout::embedded();
    let mut calibration = calibration(None);
    calibration.global.auto_calibrate_sec = 10.0;

    let item = layout
        .items()
        .find(|item| item.id == "gaze")
        .expect("gaze")
        .clone();
    let base = calibration.items["gaze"].clone();
    let mut job =
        Job::start(JobKind::LookAround, &item, &base, &calibration.global, 0.0).expect("start");
    let mut engine = Engine::new(&layout);

    let truth = LidByGaze {
        up: 0.4,
        up_squared: 0.0,
        side: 0.0,
        ..Default::default()
    };

    let mut result = None;
    for k in 0..1000 {
        let t = f64::from(k) / 60.0;
        let angle = t * 2.0;

        // The raw gaze spans ±0.5; the look-around maps it to about ±1.
        let gaze = [angle.cos() as f32, (angle * 1.3).sin() as f32];
        let raw = [gaze[0] * 0.5, gaze[1] * 0.5];

        // Both eyes see the same, so neither side fails for lack of movement.
        let mut frame = left_eye(Some(raw), open_lid(&truth, gaze));
        frame.set("gaze", "right", "x", raw[0]);
        frame.set("gaze", "right", "y", raw[1]);
        frame.set("eyelid", "right", "openness", open_lid(&truth, gaze));
        engine.ingest(&frame, t, &calibration);

        let outputs = engine.tick(t, &calibration);
        match job.advance(t, &outputs) {
            JobStep::Running(_) => {}
            JobStep::Done(done) => {
                result = Some(done);
                break;
            }
            JobStep::Failed { message } => panic!("{message}"),
        }
    }

    let result = result.expect("the job ended");
    let learned = result.calib.sides["left"].lid_by_gaze.expect("a lid model");

    assert!((learned.up - truth.up).abs() < 0.08, "{learned:?}");
    assert!(learned.side.abs() < 0.05, "{learned:?}");
}
