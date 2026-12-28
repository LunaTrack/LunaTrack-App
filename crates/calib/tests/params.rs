//! Persisted calibration: defaults, mapping, resolving and normalisation.

use calib::{
    AxisParams, Calibration, DivergenceClamp, Domain, EyeSettings, FilterMode, FilterSettings,
    FilterTuning, Layout, MapMode, MaxDivergence, Point, SideCalib,
};

fn resolved() -> Calibration {
    Calibration::default().resolve(&Layout::embedded())
}

#[test]
fn defaults_follow_the_domain() {
    // Property: default parameters are the identity map of their domain.
    let unit = AxisParams::default_for(Domain::Unit);
    let signed = AxisParams::default_for(Domain::Signed);

    assert_eq!((unit.range, unit.clamp), ([0.0, 1.0], [0.0, 1.0]));
    assert_eq!((signed.range, signed.clamp), ([-1.0, 1.0], [-1.0, 1.0]));
    assert_eq!(unit.curve, vec![Point::new(0.0, 0.0), Point::new(1.0, 1.0)]);
    assert_eq!(
        signed.curve,
        vec![Point::new(-1.0, -1.0), Point::new(1.0, 1.0)]
    );

    for x in [-1.0, -0.4, 0.0, 0.7, 1.0] {
        assert!((signed.evaluate(Domain::Signed, MapMode::Simple, x) - x).abs() < 1e-6);
        assert!((signed.evaluate(Domain::Signed, MapMode::Graph, x) - x).abs() < 1e-6);
    }
    assert!((unit.evaluate(Domain::Unit, MapMode::Simple, 0.3) - 0.3).abs() < 1e-6);
}

#[test]
fn signed_map_keeps_zero_at_zero() {
    // Property: for any (lopsided) signed range, 0 maps to 0 and the range
    // ends map to -1 and +1.
    let params = AxisParams {
        range: [-0.2, 0.8],
        ..AxisParams::default_for(Domain::Signed)
    };

    assert_eq!(params.map_simple(Domain::Signed, 0.0), 0.0);
    assert!((params.map_simple(Domain::Signed, -0.2) + 1.0).abs() < 1e-6);
    assert!((params.map_simple(Domain::Signed, 0.8) - 1.0).abs() < 1e-6);
    assert!((params.map_simple(Domain::Signed, 0.4) - 0.5).abs() < 1e-6);
    assert!((params.map_simple(Domain::Signed, -0.1) + 0.5).abs() < 1e-6);
}

#[test]
fn unit_map_is_linear_over_the_range() {
    // Property: a unit range maps lo to 0 and hi to 1 linearly.
    let params = AxisParams {
        range: [0.2, 0.6],
        ..AxisParams::default_for(Domain::Unit)
    };

    assert!((params.map_simple(Domain::Unit, 0.2)).abs() < 1e-6);
    assert!((params.map_simple(Domain::Unit, 0.4) - 0.5).abs() < 1e-6);
    assert!((params.evaluate(Domain::Unit, MapMode::Simple, 0.6) - 1.0).abs() < 1e-6);
}

#[test]
fn clamp_bounds_apply_in_both_modes() {
    // Property: the output never leaves the clamp range, whatever the mode.
    let params = AxisParams {
        clamp: [-0.25, 0.5],
        ..AxisParams::default_for(Domain::Signed)
    };

    for mode in [MapMode::Simple, MapMode::Graph] {
        assert_eq!(params.evaluate(Domain::Signed, mode, 1.0), 0.5);
        assert_eq!(params.evaluate(Domain::Signed, mode, -1.0), -0.25);
        assert_eq!(params.evaluate(Domain::Signed, mode, 5.0), 0.5);
    }
}

#[test]
fn resolve_fills_missing_entries() {
    // Property: resolving an empty calibration creates every item, side and
    // axis of the layout with domain-correct defaults. A derived axis gets none: it
    // runs on its source's calibration.
    let layout = Layout::embedded();
    let calibration = resolved();

    for item in layout.items() {
        let calib = &calibration.items[&item.id];

        for side in &item.sides {
            for axis in &item.axes {
                if axis.derived {
                    assert!(!calib.sides[&side.id].axes.contains_key(&axis.id));
                    continue;
                }

                let params = &calib.sides[&side.id].axes[&axis.id];

                assert_eq!(params.range, AxisParams::default_for(axis.domain).range);
            }
        }
    }
}

#[test]
fn resolve_keeps_unknown_entries() {
    // Property: data the layout does not mention survives resolving, with
    // only NaN repaired.
    let mut calibration = Calibration::default();
    let mut old = AxisParams::default_for(Domain::Signed);

    old.center = 0.33;
    old.range = [f32::NAN, 0.9];
    calibration
        .items
        .entry("retired".to_owned())
        .or_default()
        .sides
        .insert(
            "left".to_owned(),
            SideCalib {
                mode: MapMode::Graph,
                axes: [("legacy".to_owned(), old)].into(),
                lid_by_gaze: None,
                gaze_fit: None,
                gaze_check: None,
                wide: None,
                open_ceiling: None,
            },
        );

    // An unknown axis inside a known item is kept too.
    calibration
        .items
        .entry("gaze".to_owned())
        .or_default()
        .sides
        .entry("left".to_owned())
        .or_default()
        .axes
        .insert("w".to_owned(), AxisParams::default());

    let resolved = calibration.resolve(&Layout::embedded());
    let kept = &resolved.items["retired"].sides["left"];

    assert_eq!(kept.mode, MapMode::Graph);
    assert_eq!(kept.axes["legacy"].center, 0.33);
    assert_eq!(kept.axes["legacy"].range, [-1.0, 0.9]);
    assert!(resolved.items["gaze"].sides["left"].axes.contains_key("w"));
    assert!(resolved.items["gaze"].sides["left"].axes.contains_key("x"));
}

#[test]
fn normalization_enforces_ranges_and_domain_rules() {
    // Property: out-of-range or NaN values are repaired and the signed rule
    // (lo < 0 < hi) holds after normalising.
    let mut calibration = Calibration::default();
    calibration.global.engine_rate_hz = 1000.0;
    calibration.global.recenter_delay_sec = f32::NAN;
    calibration.global.auto_calibrate_sec = 1.0;
    calibration.global.filter_defaults.mode = FilterMode::Inherit;

    let mut messy = AxisParams::default_for(Domain::Signed);
    messy.range = [0.5, 0.9];
    messy.clamp = [3.0, -3.0];
    messy.center = f32::NAN;
    messy.curve = vec![Point::new(f32::NAN, 0.0)];
    calibration
        .items
        .entry("gaze".to_owned())
        .or_default()
        .lr_sync = 7.0;
    calibration
        .items
        .get_mut("gaze")
        .expect("gaze")
        .sides
        .entry("left".to_owned())
        .or_default()
        .axes
        .insert("x".to_owned(), messy);

    let resolved = calibration.resolve(&Layout::embedded());
    let global = &resolved.global;

    assert_eq!(global.engine_rate_hz, 240.0);
    assert_eq!(global.recenter_delay_sec, 5.0);
    assert_eq!(global.auto_calibrate_sec, 10.0);
    assert_eq!(global.filter_defaults.mode, FilterMode::Smooth);
    assert_eq!(resolved.items["gaze"].lr_sync, 1.0);

    let params = &resolved.items["gaze"].sides["left"].axes["x"];
    assert!(params.range[0] < 0.0 && params.range[1] > 0.0);
    assert_eq!(params.range[1], 0.9);
    assert_eq!(params.clamp, [-1.0, 1.0]);
    assert_eq!(params.center, 0.0);
    // A broken curve falls back to linear, which the default symmetry passes through the origin.
    assert_eq!(
        params.curve,
        vec![
            Point::new(-1.0, -1.0),
            Point::new(0.0, 0.0),
            Point::new(1.0, 1.0)
        ]
    );
}

#[test]
fn normalization_is_idempotent() {
    // Property: normalising twice equals normalising once, for the lenient
    // form and for resolving against the layout.
    let mut calibration = Calibration::default();
    let mut messy = AxisParams::default_for(Domain::Unit);

    messy.range = [1.5, -4.0];
    messy.clamp = [f32::NAN, 7.0];
    messy.center = 9.0;
    messy.filter = FilterSettings {
        mode: FilterMode::Predict,
        tuning: FilterTuning::Strength { value: 4.0 },
    };
    messy.curve = vec![
        Point::new(0.5, 2.0),
        Point::new(0.501, 0.0),
        Point::new(-3.0, 0.1),
    ];
    calibration
        .items
        .entry("eyelid".to_owned())
        .or_default()
        .sides
        .entry("left".to_owned())
        .or_default()
        .axes
        .insert("openness".to_owned(), messy.clone());
    calibration
        .items
        .entry("other".to_owned())
        .or_default()
        .sides
        .entry("a".to_owned())
        .or_default()
        .axes
        .insert("b".to_owned(), messy);

    let lenient = calibration.clone().normalized();
    assert_eq!(lenient.clone().normalized(), lenient);

    let layout = Layout::embedded();
    let once = calibration.resolve(&layout);
    assert_eq!(once.clone().resolve(&layout), once);
}

#[test]
fn calibration_json_shape_and_missing_fields() {
    // Property: calibration serialises to camelCase JSON, and a sparse or
    // empty file still loads with defaults.
    let empty: Calibration = serde_json::from_str("{}").expect("empty");
    assert_eq!(empty, Calibration::default());

    let sparse: Calibration =
        serde_json::from_str(r#"{"global":{"engineRateHz":90},"items":{"gaze":{"lrSync":0.5}}}"#)
            .expect("sparse");
    assert_eq!(sparse.global.engine_rate_hz, 90.0);
    assert_eq!(sparse.global.recenter_delay_sec, 5.0);
    assert_eq!(sparse.items["gaze"].lr_sync, 0.5);

    let json = serde_json::to_value(resolved()).expect("serialize");
    let axis = &json["items"]["gaze"]["sides"]["left"]["axes"]["x"];

    assert_eq!(json["version"], 1);
    assert_eq!(json["global"]["filterDefaults"]["mode"], "smooth");
    assert_eq!(json["items"]["gaze"]["sides"]["left"]["mode"], "simple");
    assert_eq!(axis["range"], serde_json::json!([-1.0, 1.0]));
    assert_eq!(axis["curve"][0], serde_json::json!({"x": -1.0, "y": -1.0}));
    assert_eq!(axis["filter"]["mode"], "inherit");
}

#[test]
fn symmetric_signed_curves_are_mirrored_by_normalisation() {
    // Property: a signed axis with `symmetric` set gets an odd curve; the
    // same curve on an axis with it cleared, or on a unit axis, is untouched.
    let curve = vec![
        Point::new(-1.0, -1.0),
        Point::new(0.5, 0.2),
        Point::new(1.0, 1.0),
    ];
    let params = AxisParams {
        curve: curve.clone(),
        ..AxisParams::default_for(Domain::Signed)
    };
    assert!(params.symmetric);

    let mirrored = params.clone().normalized_for(Domain::Signed).curve;
    assert_eq!(mirrored[0], Point::new(-1.0, -1.0));
    assert_eq!(mirrored[1], Point::new(-0.5, -0.2));
    assert_eq!(mirrored[2], Point::new(0.0, 0.0));

    let free = AxisParams {
        symmetric: false,
        ..params
    };
    assert_eq!(free.normalized_for(Domain::Signed).curve, curve);
    assert!(!AxisParams::default_for(Domain::Unit).symmetric);
}

#[test]
fn an_old_file_loads_with_the_eye_and_divergence_defaults() {
    // Property: a calibration without `eye` or `maxDivergence` loads with their
    // defaults, and the values it does have are kept.
    let old: Calibration =
        serde_json::from_str(r#"{"items":{"eyelid":{"lrSync":0.5,"sides":{}}}}"#).expect("old");

    assert_eq!(old.eye, EyeSettings::default());
    assert_eq!(old.items["eyelid"].max_divergence, MaxDivergence::default());
    assert_eq!(old.items["eyelid"].lr_sync, 0.5);
    assert!(!old.items["eyelid"].max_divergence.enabled);
}

#[test]
fn eye_and_divergence_values_are_brought_into_range() {
    // Property: out-of-range values are clamped and non-finite ones get the default.
    let mut calibration = Calibration::default();

    calibration.eye.divergence_clamp = DivergenceClamp {
        enabled: true,
        max_converge_x: 9.0,
        max_gap_y: f32::NAN,
    };
    calibration
        .items
        .entry("eyelid".to_owned())
        .or_default()
        .max_divergence = MaxDivergence {
        enabled: true,
        value: 0.0,
    };
    let resolved = calibration.resolve(&Layout::embedded());

    assert_eq!(resolved.eye.divergence_clamp.max_converge_x, 2.0);
    assert_eq!(resolved.eye.divergence_clamp.max_gap_y, 0.1);
    assert_eq!(resolved.items["eyelid"].max_divergence.value, 0.05);

    calibration = Calibration::default();
    calibration
        .items
        .entry("eyelid".to_owned())
        .or_default()
        .max_divergence = MaxDivergence {
        enabled: false,
        value: f32::INFINITY,
    };
    let resolved = calibration.resolve(&Layout::embedded());

    assert_eq!(resolved.items["eyelid"].max_divergence.value, 0.3);
}

#[test]
fn widen_settings_and_wide_level_load_repair_and_round_trip() {
    // Property: an old file gets the widen off with a 25% dead zone and no wide level;
    // the dead zone is kept in range, a non-finite wide level is dropped, a stored
    // widen params entry goes, and the names are the ones the frontend reads.
    let old: Calibration = serde_json::from_str(r#"{"eye":{"gazeMode":"fused"}}"#).expect("old");
    assert!(!old.eye.widen);
    assert_eq!(old.eye.widen_dead_zone, 0.25);

    let stored = serde_json::json!({
        "eye": { "widen": true, "widenDeadZone": 2.0 },
        "items": {
            "eyelid": {
                "sides": {
                    "left": { "wide": 0.66, "axes": { "widen": { "range": [0.2, 0.4] } } },
                    "right": { "wide": null }
                }
            }
        }
    });
    let calibration: Calibration = serde_json::from_value(stored).expect("stored");
    let resolved = calibration.resolve(&Layout::embedded());
    let sides = &resolved.items["eyelid"].sides;

    assert!(resolved.eye.widen);
    assert_eq!(resolved.eye.widen_dead_zone, 0.8);
    assert_eq!(sides["left"].wide, Some(0.66));
    assert!(!sides["left"].axes.contains_key("widen"));
    assert_eq!(sides["right"].wide, None);

    let json = serde_json::to_value(&resolved).expect("write");
    assert_eq!(json["eye"]["widen"], true);
    assert!(
        json["items"]["eyelid"]["sides"]["right"]
            .get("wide")
            .is_none()
    );

    let mut broken = Calibration::default();
    broken.eye.widen_dead_zone = f32::NAN;
    broken
        .items
        .entry("eyelid".to_owned())
        .or_default()
        .sides
        .entry("left".to_owned())
        .or_default()
        .wide = Some(f32::INFINITY);
    let repaired = broken.normalized();

    assert_eq!(repaired.eye.widen_dead_zone, 0.25);
    assert_eq!(repaired.items["eyelid"].sides["left"].wide, None);
}

#[test]
fn eye_settings_serialize_in_camel_case() {
    // Property: the new settings use the names the frontend reads.
    let json = serde_json::to_value(resolved()).expect("serialize");

    assert_eq!(json["eye"]["gazeMode"], "independent");
    assert_eq!(json["eye"]["dominantEye"], "left");

    // JSON numbers come back as f64, so the f32 defaults are compared with a tolerance.
    let converge = json["eye"]["divergenceClamp"]["maxConvergeX"]
        .as_f64()
        .expect("number");
    let value = json["items"]["eyelid"]["maxDivergence"]["value"]
        .as_f64()
        .expect("number");

    assert!((converge - 0.1).abs() < 1e-6);
    assert!((value - 0.3).abs() < 1e-6);
}

#[test]
fn lid_by_gaze_is_repaired_and_left_out_when_absent() {
    // Property: a saved lid model is forced into its limits, and a side without one
    // writes no field, so older files stay as they were.
    let json = serde_json::json!({
        "items": {
            "gaze": {
                "sides": {
                    "left": { "lidByGaze": { "up": 9.0, "upSquared": 0.1, "side": 0.0 } },
                    "right": {}
                }
            }
        }
    });

    let calibration: Calibration = serde_json::from_value(json).expect("parse");
    let calibration = calibration.normalized();
    let sides = &calibration.items["gaze"].sides;

    assert_eq!(sides["left"].lid_by_gaze.expect("model").up, 0.6);
    assert!(sides["right"].lid_by_gaze.is_none());

    let written = serde_json::to_value(&sides["right"]).expect("write");
    assert!(written.get("lidByGaze").is_none());
}

#[test]
fn an_old_unit_brow_calibration_is_not_read_as_signed() {
    // Property: the brow was a unit `amount` axis. Its stored range would flip the
    // sign of a signed map, so the signed brow is a new axis that starts from the
    // defaults, whatever the old one held.
    let stored = serde_json::json!({
        "items": {
            "brow": {
                "sides": {
                    "left": { "axes": { "amount": { "range": [0.3, 0.8] } } },
                    "right": { "axes": { "amount": { "range": [0.2, 0.9] } } }
                }
            }
        }
    });
    let calibration: Calibration = serde_json::from_value(stored).expect("stored calibration");
    let resolved = calibration.resolve(&Layout::embedded());

    for side in ["left", "right"] {
        assert_eq!(
            resolved.items["brow"].sides[side].axes["level"],
            AxisParams::default_for(Domain::Signed).normalized_for(Domain::Signed),
            "{side}"
        );
    }
}
