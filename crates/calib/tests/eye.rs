//! The eye post stage: closed-eye handling, gaze modes and the divergence clamp.
//!
//! Most tests drive [`EyeStage`] directly with explicit time. The last few go
//! through the engine, to check that the stage is wired in and that a layout
//! without eyelids leaves it out.

use calib::eye::{EyeFrame, EyeStage, smoothstep};
use calib::{
    AxisKey, Calibration, DivergenceClamp, Engine, EyeSettings, EyeSide, FilterMode,
    FilterSettings, FilterTuning, GazeMode, Layout, RawFrame,
};

/// A frame with the given gaze `[side][axis]` and lid openness, every axis
/// provided and clamped to -1..1.
fn frame(gaze: [[f32; 2]; 2], lid: [f32; 2]) -> EyeFrame {
    EyeFrame {
        gaze,
        lid,
        clamp: [[[-1.0, 1.0]; 2]; 2],
        active: true,
    }
}

/// Settings with the divergence clamp off, so a test sees the blend alone.
fn plain() -> EyeSettings {
    EyeSettings {
        divergence_clamp: DivergenceClamp {
            enabled: false,
            ..DivergenceClamp::default()
        },
        ..EyeSettings::default()
    }
}

/// Asserts two gaze points match within a small tolerance.
fn assert_gaze(actual: [[f32; 2]; 2], expected: [[f32; 2]; 2]) {
    for side in 0..2 {
        for axis in 0..2 {
            let (a, e) = (actual[side][axis], expected[side][axis]);

            assert!(
                (a - e).abs() < 1e-5,
                "side {side} axis {axis}: got {a}, expected {e} (all {actual:?})"
            );
        }
    }
}

/// Both eyes open with the right eye at `offset` from the left, to learn it.
fn learn(stage: &mut EyeStage, offset: [f32; 2]) {
    let gaze = [[0.0, 0.0], [offset[0], offset[1]]];

    stage.apply(0.0, &plain(), &frame(gaze, [1.0, 1.0]));
}

#[test]
fn smoothstep_is_flat_outside_and_smooth_inside() {
    // Property: 0 at the start, 1 at the end, half way at the middle, and flat
    // outside, so a lid fades in without a kink at either edge.
    assert_eq!(smoothstep(0.2, 0.5, 0.1), 0.0);
    assert_eq!(smoothstep(0.2, 0.5, 0.2), 0.0);
    assert!((smoothstep(0.2, 0.5, 0.35) - 0.5).abs() < 1e-6);
    assert_eq!(smoothstep(0.2, 0.5, 0.5), 1.0);
    assert_eq!(smoothstep(0.2, 0.5, 0.9), 1.0);
    assert_eq!(smoothstep(0.2, 0.5, f32::NAN), 0.0);
}

#[test]
fn a_closed_eye_follows_the_open_one_with_the_learned_offset() {
    // Property: a shut left eye takes the right eye's gaze minus the offset that was
    // learned while both were open. The open right eye itself does not move.
    let mut stage = EyeStage::default();

    // The right eye sits 0.2 to the right of the left one.
    learn(&mut stage, [0.2, 0.0]);

    let gaze = [[-0.5, -0.5], [0.6, 0.1]];
    let out = stage.apply(0.1, &plain(), &frame(gaze, [0.0, 1.0]));

    assert_gaze(out, [[0.4, 0.1], [0.6, 0.1]]);
}

#[test]
fn a_squint_moves_the_closed_eye_part_of_the_way() {
    // Property: a lid at 0.35 is between open and shut, so the eye moves about half way.
    let mut stage = EyeStage::default();
    learn(&mut stage, [0.2, 0.0]);

    let gaze = [[-0.5, -0.5], [0.6, 0.1]];
    let out = stage.apply(0.1, &plain(), &frame(gaze, [0.35, 1.0]));

    // Halfway from -0.5 to 0.4 is -0.05, and from -0.5 to 0.1 in y is -0.2.
    assert_gaze(out, [[-0.05, -0.2], [0.6, 0.1]]);
}

#[test]
fn a_fully_open_eye_is_not_moved() {
    // Property: at or above the open threshold the eye keeps its own gaze, even
    // when the other eye is shut.
    let mut stage = EyeStage::default();
    learn(&mut stage, [0.2, 0.0]);

    let gaze = [[-0.5, -0.5], [0.6, 0.1]];
    let out = stage.apply(0.1, &plain(), &frame(gaze, [0.5, 1.0]));

    assert_gaze(out, gaze);
}

#[test]
fn the_offset_moves_toward_new_values_on_its_time_constant() {
    // Property: the offset approaches the current right-minus-left gap with
    // alpha = 1 - exp(-dt / 0.3), so after dt = 0.3 s it has covered 63% of the way.
    let mut stage = EyeStage::default();
    learn(&mut stage, [0.2, 0.0]);

    // The right eye now sits 0.6 away, for 0.3 s.
    let both_open = frame([[0.0, 0.0], [0.6, 0.0]], [1.0, 1.0]);
    stage.apply(0.3, &plain(), &both_open);

    let alpha = 1.0 - (-1.0_f64).exp();
    let expected_offset = 0.2 + 0.4 * alpha as f32;

    // The left eye shut, with the right at 0.6, reveals the learned offset.
    let out = stage.apply(0.3, &plain(), &frame([[0.0, 0.0], [0.6, 0.0]], [0.0, 1.0]));

    assert!(
        (out[0][0] - (0.6 - expected_offset)).abs() < 1e-4,
        "{out:?}"
    );
}

#[test]
fn both_shut_holds_the_last_gaze_and_opening_releases_it() {
    // Property: while both eyes are shut the gaze stays where it was, and it moves
    // again as soon as one eye opens.
    let mut stage = EyeStage::default();

    let before = stage.apply(0.0, &plain(), &frame([[0.1, 0.0], [0.5, 0.0]], [1.0, 1.0]));
    assert_gaze(before, [[0.1, 0.0], [0.5, 0.0]]);

    let shut = stage.apply(0.1, &plain(), &frame([[-0.9, 0.0], [0.9, 0.0]], [0.0, 0.0]));
    assert_gaze(shut, [[0.1, 0.0], [0.5, 0.0]]);

    let open = stage.apply(0.2, &plain(), &frame([[0.3, 0.0], [0.3, 0.0]], [1.0, 1.0]));
    assert_gaze(open, [[0.3, 0.0], [0.3, 0.0]]);
}

#[test]
fn fused_gives_both_eyes_the_mean() {
    // Property: fused mode outputs the mean of the two gazes on both eyes.
    let mut stage = EyeStage::default();
    let settings = EyeSettings {
        gaze_mode: GazeMode::Fused,
        ..plain()
    };

    let out = stage.apply(0.0, &settings, &frame([[0.2, 0.0], [0.6, 0.4]], [1.0, 1.0]));

    assert_gaze(out, [[0.4, 0.2], [0.4, 0.2]]);
}

#[test]
fn dominant_gives_both_eyes_the_chosen_eye() {
    // Property: dominant mode copies the chosen eye's gaze onto both eyes.
    let mut stage = EyeStage::default();
    let left = EyeSettings {
        gaze_mode: GazeMode::Dominant,
        dominant_eye: EyeSide::Left,
        ..plain()
    };
    let right = EyeSettings {
        dominant_eye: EyeSide::Right,
        ..left.clone()
    };
    let gaze = [[0.2, 0.1], [0.6, 0.4]];

    assert_gaze(
        stage.apply(0.0, &left, &frame(gaze, [1.0, 1.0])),
        [[0.2, 0.1], [0.2, 0.1]],
    );
    assert_gaze(
        stage.apply(0.0, &right, &frame(gaze, [1.0, 1.0])),
        [[0.6, 0.4], [0.6, 0.4]],
    );
}

#[test]
fn one_missing_gaze_side_is_left_alone() {
    // Property: with one gaze side not provided, neither mode changes the values.
    let mut stage = EyeStage::default();
    let fused = EyeSettings {
        gaze_mode: GazeMode::Fused,
        ..plain()
    };
    let gaze = [[0.2, 0.0], [0.6, 0.4]];
    let inactive = EyeFrame {
        active: false,
        ..frame(gaze, [1.0, 1.0])
    };

    assert_gaze(stage.apply(0.0, &fused, &inactive), gaze);
}

#[test]
fn outward_turning_is_removed() {
    // Property: with the right eye further right than the left, both eyes go to
    // their mean, so the pair doesn't splay.
    let mut stage = EyeStage::default();
    let settings = EyeSettings::default();

    let out = stage.apply(0.0, &settings, &frame([[0.2, 0.0], [0.6, 0.0]], [1.0, 1.0]));

    assert_gaze(out, [[0.4, 0.0], [0.4, 0.0]]);
}

#[test]
fn inward_turning_is_capped() {
    // Property: the gap between the eyes in x never exceeds maxConvergeX (0.1). Both
    // eyes move toward their mean by the excess.
    let mut stage = EyeStage::default();
    let settings = EyeSettings::default();

    let out = stage.apply(
        0.0,
        &settings,
        &frame([[0.9, 0.0], [-0.1, 0.0]], [1.0, 1.0]),
    );

    assert_gaze(out, [[0.45, 0.0], [0.35, 0.0]]);
}

#[test]
fn vertical_gap_is_capped() {
    // Property: the vertical gap never exceeds maxGapY (0.1), in either direction.
    let mut stage = EyeStage::default();
    let settings = EyeSettings::default();

    let out = stage.apply(
        0.0,
        &settings,
        &frame([[0.0, 0.5], [0.0, -0.5]], [1.0, 1.0]),
    );

    assert_gaze(out, [[0.0, 0.05], [0.0, -0.05]]);
}

#[test]
fn fused_mode_ignores_the_divergence_clamp() {
    // Property: the clamp only applies in independent mode. Fused mode gives the mean
    // and nothing else.
    let mut stage = EyeStage::default();
    let fused = EyeSettings {
        gaze_mode: GazeMode::Fused,
        ..EyeSettings::default()
    };

    let out = stage.apply(0.0, &fused, &frame([[0.9, 0.0], [-0.1, 0.0]], [1.0, 1.0]));

    assert_gaze(out, [[0.4, 0.0], [0.4, 0.0]]);
}

#[test]
fn a_disabled_clamp_lets_the_eyes_diverge() {
    // Property: with the clamp turned off, independent eyes keep their own gaze.
    let mut stage = EyeStage::default();
    let settings = EyeSettings {
        divergence_clamp: DivergenceClamp {
            enabled: false,
            ..DivergenceClamp::default()
        },
        ..EyeSettings::default()
    };
    let gaze = [[0.2, 0.3], [0.6, -0.3]];

    assert_gaze(stage.apply(0.0, &settings, &frame(gaze, [1.0, 1.0])), gaze);
}

/// A layout with a gaze item and no eyelids, for the no-op check.
const GAZE_ONLY: &str = r#"{
  "version": 1,
  "groups": [{
    "id": "eye",
    "label": "eye",
    "items": [{
      "id": "gaze",
      "label": "gaze",
      "sides": [{ "id": "left", "label": "left" }, { "id": "right", "label": "right" }],
      "axes": [
        { "id": "x", "label": "x", "domain": "signed", "centerable": true },
        { "id": "y", "label": "y", "domain": "signed", "centerable": true }
      ],
      "lrSync": true,
      "gazeView": true
    }]
  }]
}"#;

/// The calibration with the filters off, so the engine shows the stage's effect.
fn unfiltered(layout: &Layout) -> Calibration {
    let mut calibration = Calibration::default();

    calibration.global.filter_defaults = FilterSettings {
        mode: FilterMode::None,
        tuning: FilterTuning::Strength { value: 0.5 },
    };

    calibration.resolve(layout)
}

#[test]
fn a_layout_without_eyelids_leaves_the_stage_out() {
    // Property: with no eyelid axis the stage does nothing, so even the default
    // divergence clamp leaves the gaze as it was sent.
    let layout = Layout::parse(GAZE_ONLY).expect("layout");
    let mut engine = Engine::new(&layout);
    let calibration = unfiltered(&layout);

    let mut raw = RawFrame::new();
    raw.set("gaze", "left", "x", 0.2);
    raw.set("gaze", "right", "x", 0.6);
    engine.ingest(&raw, 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);

    assert_eq!(
        out.get(&AxisKey::new("gaze", "left", "x"))
            .expect("l")
            .final_value,
        0.2
    );
    assert_eq!(
        out.get(&AxisKey::new("gaze", "right", "x"))
            .expect("r")
            .final_value,
        0.6
    );
}

#[test]
fn gaze_ignores_lr_sync_even_when_the_layout_asks_for_it() {
    // Property: a layout that marks gaze with lrSync still gets no blend between the
    // eyes, because the stage owns that.
    let layout = Layout::parse(GAZE_ONLY).expect("layout");
    let mut engine = Engine::new(&layout);
    let mut calibration = unfiltered(&layout);

    calibration.items.get_mut("gaze").expect("gaze").lr_sync = 1.0;

    let mut raw = RawFrame::new();
    raw.set("gaze", "left", "x", 0.3);
    raw.set("gaze", "right", "x", 0.1);
    engine.ingest(&raw, 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);

    assert_eq!(
        out.get(&AxisKey::new("gaze", "left", "x"))
            .expect("l")
            .final_value,
        0.3
    );
    assert_eq!(
        out.get(&AxisKey::new("gaze", "right", "x"))
            .expect("r")
            .final_value,
        0.1
    );
}

#[test]
fn the_engine_reports_the_stage_in_final_and_keeps_value() {
    // Property: the stage writes its result to `final`, and `value` still shows the
    // calibrated gaze before the stage.
    let layout = Layout::embedded();
    let mut engine = Engine::new(&layout);
    let calibration = unfiltered(&layout);

    let mut raw = RawFrame::new();
    raw.set("gaze", "left", "x", 0.2);
    raw.set("gaze", "right", "x", 0.6);
    raw.set("eyelid", "left", "openness", 1.0);
    raw.set("eyelid", "right", "openness", 1.0);
    engine.ingest(&raw, 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);
    let left = out.get(&AxisKey::new("gaze", "left", "x")).expect("l");

    assert_eq!(left.value, 0.2);
    assert!((left.final_value - 0.4).abs() < 1e-6);
}

#[test]
fn reset_item_forgets_the_learned_offset() {
    // Property: after reset_item("gaze") the offset is gone, so a closed eye follows
    // the other eye with no offset until the eyes are seen open again.
    let layout = Layout::embedded();
    let mut engine = Engine::new(&layout);
    let mut calibration = unfiltered(&layout);
    calibration.eye = EyeSettings {
        divergence_clamp: DivergenceClamp {
            enabled: false,
            ..DivergenceClamp::default()
        },
        ..EyeSettings::default()
    };

    let mut open = RawFrame::new();
    open.set("gaze", "left", "x", 0.0);
    open.set("gaze", "right", "x", 0.2);
    open.set("eyelid", "left", "openness", 1.0);
    open.set("eyelid", "right", "openness", 1.0);
    engine.ingest(&open, 0.0, &calibration);
    engine.tick(0.0, &calibration);

    engine.reset_item("gaze");

    let mut shut = RawFrame::new();
    shut.set("gaze", "left", "x", -0.5);
    shut.set("gaze", "right", "x", 0.6);
    shut.set("eyelid", "left", "openness", 0.0);
    shut.set("eyelid", "right", "openness", 1.0);
    engine.ingest(&shut, 0.1, &calibration);

    let out = engine.tick(0.1, &calibration);
    let left = out.get(&AxisKey::new("gaze", "left", "x")).expect("l");

    assert!(
        (left.final_value - 0.6).abs() < 1e-6,
        "{}",
        left.final_value
    );
}

#[test]
fn eye_settings_default_to_independent_clamped_and_no_widen() {
    // Property: a fresh install keeps the eyes close together and sends no widen.
    let settings = EyeSettings::default();

    assert_eq!(settings.gaze_mode, GazeMode::Independent);
    assert_eq!(settings.dominant_eye, EyeSide::Left);
    assert!(settings.divergence_clamp.enabled);
    assert_eq!(settings.divergence_clamp.max_converge_x, 0.1);
    assert_eq!(settings.divergence_clamp.max_gap_y, 0.1);
    assert!(!settings.widen);
}
