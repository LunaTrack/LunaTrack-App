//! Filters, their parameter specs and strength mapping.

use std::collections::BTreeMap;

use calib::{FilterMode, FilterSettings, FilterTuning, build, param_specs, resolve_params};

fn strength(value: f32) -> FilterTuning {
    FilterTuning::Strength { value }
}

fn custom(pairs: &[(&str, f32)]) -> FilterTuning {
    FilterTuning::Custom {
        params: pairs.iter().map(|&(k, v)| (k.to_owned(), v)).collect(),
        strength: None,
    }
}

#[test]
fn hold_outputs_the_last_input() {
    // Property: the None filter returns the newest sample, 0 before any.
    let mut filter = build(FilterMode::None, &strength(0.5), false);

    assert_eq!(filter.output(0.0), 0.0);
    filter.ingest(0.3, 0.1);
    assert_eq!(filter.output(0.2), 0.3);
    filter.ingest(-0.7, 0.3);
    assert_eq!(filter.output(0.4), -0.7);

    filter.reset();
    assert_eq!(filter.output(0.5), 0.0);
}

#[test]
fn inherit_builds_like_none() {
    // Property: an unresolved Inherit degrades to the hold filter.
    let mut filter = build(FilterMode::Inherit, &strength(1.0), false);

    filter.ingest(0.9, 0.0);
    assert_eq!(filter.output(0.01), 0.9);
}

#[test]
fn one_euro_starts_on_the_first_input_and_converges() {
    // Property: the first sample causes no jump and a constant input is
    // approached monotonically and reached.
    let mut filter = build(FilterMode::Smooth, &strength(0.5), false);

    filter.ingest(0.4, 0.0);
    assert_eq!(filter.output(0.0), 0.4);

    filter.ingest(1.0, 0.0);
    let mut previous = filter.output(0.0);
    for k in 1..=600 {
        let t = f64::from(k) / 60.0;
        let value = filter.output(t);

        assert!(value >= previous && value <= 1.0);
        previous = value;
    }
    assert!((previous - 1.0).abs() < 1e-3);
}

#[test]
fn zero_or_negative_dt_returns_the_last_output() {
    // Property: evaluating twice at the same time (or earlier) changes nothing.
    let mut filter = build(FilterMode::Smooth, &strength(0.5), false);

    filter.ingest(0.0, 0.0);
    filter.ingest(1.0, 0.01);
    let a = filter.output(0.05);

    assert_eq!(filter.output(0.05), a);
    assert_eq!(filter.output(0.01), a);
}

#[test]
fn faster_ticks_than_inputs_give_no_step_pattern() {
    // Property: with 30 Hz input and 60 Hz evaluation on a ramp, consecutive
    // output deltas stay roughly uniform instead of alternating with zero.
    let tuning = custom(&[("minCutoff", 2.0), ("beta", 0.0)]);
    let mut filter = build(FilterMode::Smooth, &tuning, false);

    let mut outputs = Vec::new();
    for k in 0..240 {
        let t = f64::from(k) / 60.0;

        if k % 2 == 0 {
            filter.ingest(t as f32, t);
        }
        outputs.push(filter.output(t));
    }

    let deltas: Vec<f32> = outputs.windows(2).skip(120).map(|w| w[1] - w[0]).collect();
    let min = deltas.iter().copied().fold(f32::MAX, f32::min);
    let max = deltas.iter().copied().fold(f32::MIN, f32::max);

    assert!(min > 0.0 && min > 0.5 * max, "min {min} max {max}");
}

#[test]
fn speed_adaptation_reduces_lag() {
    // Property: a larger beta follows a fast ramp more closely, even though
    // ticks outnumber inputs.
    let run = |beta: f32| {
        let mut filter = build(
            FilterMode::Smooth,
            &custom(&[("minCutoff", 0.5), ("beta", beta)]),
            false,
        );
        let mut last = (0.0, 0.0);

        for k in 0..180 {
            let t = f64::from(k) / 60.0;
            let x = 3.0 * t as f32;

            if k % 2 == 0 {
                filter.ingest(x, t);
            }
            last = (x, filter.output(t));
        }

        last.0 - last.1
    };

    assert!(run(1.0) < run(0.0));
}

#[test]
fn predict_leads_a_ramp_and_respects_max_step() {
    // Property: Predict is ahead of Smooth with identical smoothing, and the
    // lead never exceeds maxStep.
    let base = [("minCutoff", 1.0), ("beta", 0.0), ("dCutoff", 5.0)];
    let with = |extra: &[(&str, f32)]| {
        let all: Vec<(&str, f32)> = base.iter().chain(extra).copied().collect();

        custom(&all)
    };

    let drive = |mode, tuning: &FilterTuning, slope: f32| {
        let mut filter = build(mode, tuning, false);
        let mut out = 0.0;

        for k in 0..120 {
            let t = f64::from(k) / 60.0;

            if k % 2 == 0 {
                filter.ingest(slope * t as f32, t);
            }
            out = filter.output(t);
        }

        out
    };

    let smooth = drive(FilterMode::Smooth, &with(&[]), 0.5);
    let predict = drive(
        FilterMode::Predict,
        &with(&[("leadMs", 100.0), ("maxStep", 1.0)]),
        0.5,
    );
    assert!(predict > smooth + 0.03, "smooth {smooth} predict {predict}");

    // A steep ramp wants a lead of about 1.0, which maxStep cuts to 0.15.
    let steep_smooth = drive(FilterMode::Smooth, &with(&[]), 10.0);
    let steep = drive(
        FilterMode::Predict,
        &with(&[("leadMs", 100.0), ("maxStep", 0.15)]),
        10.0,
    );
    assert!(
        (steep - steep_smooth - 0.15).abs() < 1e-4,
        "{steep} {steep_smooth}"
    );
}

#[test]
fn predict_lead_vanishes_when_input_stops() {
    // Property: after the input stalls the extrapolation fades out.
    let tuning = custom(&[("leadMs", 100.0), ("maxStep", 1.0)]);
    let mut filter = build(FilterMode::Predict, &tuning, false);

    for k in 0..30 {
        let t = f64::from(k) / 30.0;
        filter.ingest(t as f32, t);
        filter.output(t);
    }

    let held = 29.0 / 30.0;
    let mut smooth = build(FilterMode::Smooth, &tuning, false);
    for k in 0..30 {
        let t = f64::from(k) / 30.0;
        smooth.ingest(t as f32, t);
        smooth.output(t);
    }

    let (a, b) = (filter.output(held + 5.0), smooth.output(held + 5.0));
    assert!((a - b).abs() < 1e-5);
}

#[test]
fn strength_params_lie_within_specs() {
    // Property: for any strength every resolved parameter is inside its spec
    // and only the mode's parameters appear.
    for mode in [FilterMode::Smooth, FilterMode::Predict] {
        let specs = param_specs(mode);

        for step in 0..=20 {
            let params = resolve_params(mode, &strength(step as f32 / 20.0), false);

            assert_eq!(params.len(), specs.len());
            for spec in &specs {
                let v = params[&spec.id];

                assert!(v >= spec.min && v <= spec.max, "{} = {v}", spec.id);
            }
        }
    }

    assert!(param_specs(FilterMode::None).is_empty());
    assert!(resolve_params(FilterMode::None, &strength(0.5), false).is_empty());
}

#[test]
fn heavier_strength_smooths_more() {
    // Property: the min cutoff falls as strength grows, from ~10 Hz to ~0.3 Hz.
    let low = resolve_params(FilterMode::Smooth, &strength(0.0), false)["minCutoff"];
    let high = resolve_params(FilterMode::Smooth, &strength(1.0), false)["minCutoff"];

    assert!((low - 10.0).abs() < 1e-3 && (high - 0.3).abs() < 1e-3);
    assert!(resolve_params(FilterMode::Smooth, &strength(0.5), false)["minCutoff"] < low);
    assert_eq!(
        resolve_params(FilterMode::Predict, &strength(1.0), false)["leadMs"],
        50.0
    );
}

#[test]
fn custom_tuning_wins_and_is_clamped() {
    // Property: custom values replace the strength mapping, are clamped to
    // their specs, and missing or NaN ones fall back to the 0.5 default.
    let params = resolve_params(
        FilterMode::Predict,
        &custom(&[("minCutoff", 99.0), ("beta", -1.0), ("leadMs", f32::NAN)]),
        false,
    );
    let middle = resolve_params(FilterMode::Predict, &strength(0.5), false);

    assert_eq!(params["minCutoff"], 20.0);
    assert_eq!(params["beta"], 0.0);
    assert_eq!(params["leadMs"], middle["leadMs"]);
    assert_eq!(params["dCutoff"], middle["dCutoff"]);
    assert_eq!(params["maxStep"], middle["maxStep"]);

    let specs = param_specs(FilterMode::Predict);
    for spec in specs {
        assert_eq!(spec.default_value, middle[&spec.id]);
    }
}

#[test]
fn settings_normalize_and_serialize() {
    // Property: settings are repaired idempotently and have the documented
    // camelCase JSON shape.
    assert_eq!(FilterSettings::default().mode, FilterMode::Inherit);

    let broken = FilterSettings {
        mode: FilterMode::Smooth,
        tuning: strength(f32::NAN),
    };
    let fixed = broken.normalized();
    assert_eq!(fixed.tuning, strength(0.5));
    assert_eq!(fixed.clone().normalized(), fixed);

    let wild = FilterSettings {
        mode: FilterMode::Predict,
        tuning: FilterTuning::Custom {
            params: BTreeMap::from([("beta".to_owned(), 50.0), ("x".to_owned(), f32::NAN)]),
            strength: None,
        },
    }
    .normalized();
    assert_eq!(wild.tuning, custom(&[("beta", 4.0)]));

    let json = serde_json::to_value(FilterSettings::default()).expect("serialize");
    assert_eq!(
        json,
        serde_json::json!({"mode": "inherit", "tuning": {"kind": "strength", "value": 0.5}})
    );

    let spec = serde_json::to_value(&param_specs(FilterMode::Smooth)[0]).expect("serialize");
    assert!(spec.get("labelKey").is_some() && spec.get("default").is_some());
}

#[test]
fn custom_tuning_keeps_a_valid_source_strength() {
    // Property: normalising a custom tuning keeps the strength it came from,
    // clamped to 0..1, and drops one that is not a number.
    let normalize = |strength| {
        FilterSettings {
            mode: FilterMode::Smooth,
            tuning: FilterTuning::Custom {
                params: BTreeMap::new(),
                strength,
            },
        }
        .normalized()
        .tuning
    };

    let kept = |tuning| match tuning {
        FilterTuning::Custom { strength, .. } => strength,
        FilterTuning::Strength { .. } => panic!("stays custom"),
    };

    assert_eq!(kept(normalize(Some(0.7))), Some(0.7));
    assert_eq!(kept(normalize(Some(3.0))), Some(1.0));
    assert_eq!(kept(normalize(Some(f32::NAN))), None);
    assert_eq!(kept(normalize(None)), None);
}

#[test]
fn the_fast_curve_reacts_sooner() {
    // Property: at one strength the eyelid curve has more speed adaptation and a
    // quicker speed estimate, and leaves the rest smoothing as much.
    let standard = resolve_params(FilterMode::Smooth, &strength(0.5), false);
    let fast = resolve_params(FilterMode::Smooth, &strength(0.5), true);

    assert!(fast["beta"] > standard["beta"]);
    assert!(fast["dCutoff"] > standard["dCutoff"]);
    assert_eq!(fast["minCutoff"], standard["minCutoff"]);
}
