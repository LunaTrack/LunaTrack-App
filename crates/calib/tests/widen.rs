//! The eyelid's widen: worked out from the openness above the open level.

use std::collections::BTreeSet;

use calib::{
    AxisKey, AxisOutput, Calibration, Engine, FilterMode, FilterSettings, FilterTuning, Layout,
    LidByGaze, RawFrame,
};

/// Eyelids from 0.1 closed to 0.5 open, unfiltered, with the widen on and its default
/// dead zone.
fn calibration() -> Calibration {
    let layout = Layout::embedded();
    let mut calibration = Calibration::default();

    calibration.global.filter_defaults = FilterSettings {
        mode: FilterMode::None,
        tuning: FilterTuning::Strength { value: 0.5 },
    };
    calibration.eye.widen = true;
    let mut calibration = calibration.resolve(&layout);

    for side in ["left", "right"] {
        calibration
            .items
            .get_mut("eyelid")
            .and_then(|item| item.sides.get_mut(side))
            .and_then(|side| side.axes.get_mut("openness"))
            .expect("lid")
            .range = [0.1, 0.5];
    }

    calibration
}

/// Sets both eyes' measured wide level.
fn with_wide(mut calibration: Calibration, wide: f32) -> Calibration {
    for side in ["left", "right"] {
        calibration
            .items
            .get_mut("eyelid")
            .and_then(|item| item.sides.get_mut(side))
            .expect("side")
            .wide = Some(wide);
    }

    calibration
}

/// Both eyes' raw lids, and the left gaze when given.
fn frame(left: f32, right: f32, gaze: Option<[f32; 2]>) -> RawFrame {
    let mut frame = RawFrame::new();

    frame.set("eyelid", "left", "openness", left);
    frame.set("eyelid", "right", "openness", right);
    if let Some([x, y]) = gaze {
        frame.set("gaze", "left", "x", x);
        frame.set("gaze", "left", "y", y);
    }
    frame
}

/// The left eye's openness and widen after `frames`, one per 1/60 s.
fn left_after(calibration: &Calibration, frames: &[RawFrame]) -> (AxisOutput, AxisOutput) {
    let mut engine = Engine::new(&Layout::embedded());
    let mut last = None;

    for (k, frame) in frames.iter().enumerate() {
        let t = k as f64 / 60.0;

        engine.ingest(frame, t, calibration);
        last = Some(engine.tick(t, calibration));
    }

    let out = last.expect("a frame");
    let get = |axis: &str| *out.get(&AxisKey::new("eyelid", "left", axis)).expect(axis);

    (get("openness"), get("widen"))
}

/// The left widen for a steady raw lid.
fn left_widen(calibration: &Calibration, lid: f32) -> f32 {
    left_after(calibration, &[frame(lid, lid, None)])
        .1
        .final_value
}

#[test]
fn widen_rises_past_the_dead_zone_to_the_wide_level() {
    // Property: with open 0.5 and wide 0.7, the widen is 0 up to the dead zone's end
    // (25% of the way, 0.55), half way between that and wide, and full from wide on.
    let calibration = with_wide(calibration(), 0.7);

    assert_eq!(left_widen(&calibration, 0.3), 0.0);
    assert_eq!(left_widen(&calibration, 0.5), 0.0);
    assert_eq!(left_widen(&calibration, 0.549), 0.0);
    assert!((left_widen(&calibration, 0.625) - 0.5).abs() < 1e-4);
    assert_eq!(left_widen(&calibration, 0.7), 1.0);
    assert_eq!(left_widen(&calibration, 0.9), 1.0);
}

#[test]
fn the_openness_stays_within_its_bounds() {
    // Property: the widen takes what lies above open; the openness itself is unchanged
    // and still ends at 1.
    let calibration = with_wide(calibration(), 0.7);
    let (openness, widen) = left_after(&calibration, &[frame(0.8, 0.8, None)]);

    assert!(openness.mapped > 1.0);
    assert_eq!(openness.final_value, 1.0);
    assert_eq!(widen.final_value, 1.0);
    assert_eq!(widen.raw, 0.8);
}

#[test]
fn without_a_measured_wide_level_the_fallback_is_used() {
    // Property: with no wide level, wide is 1.15 times open (0.575), so the dead zone
    // ends at 0.51875. A stored wide level at or below open is no level either, and
    // neither is one under 1.05 times open (0.51 here), which noise would fill.
    for calibration in [
        calibration(),
        with_wide(calibration(), 0.45),
        with_wide(calibration(), 0.51),
    ] {
        assert_eq!(left_widen(&calibration, 0.518), 0.0);
        assert!((left_widen(&calibration, 0.546875) - 0.5).abs() < 1e-4);
        assert_eq!(left_widen(&calibration, 0.575), 1.0);
    }
}

#[test]
fn the_widen_does_not_hang_on_the_closed_level() {
    // Property: the widen is the lid's ratio to open, so a closed level far off (a
    // missed closure in the eyelid job) changes nothing.
    let near = with_wide(calibration(), 0.7);
    let mut far = near.clone();
    far.items
        .get_mut("eyelid")
        .and_then(|item| item.sides.get_mut("left"))
        .and_then(|side| side.axes.get_mut("openness"))
        .expect("lid")
        .range = [0.45, 0.5];

    for lid in [0.5, 0.56, 0.6, 0.65, 0.7] {
        assert!(
            (left_widen(&near, lid) - left_widen(&far, lid)).abs() < 1e-5,
            "{lid}"
        );
    }
}

#[test]
fn the_dead_zone_and_the_switch_apply() {
    // Property: a dead zone of 0 starts the widen right at open, and with the widen
    // off it stays 0 however wide the eye is.
    let mut calibration = with_wide(calibration(), 0.7);

    calibration.eye.widen_dead_zone = 0.0;
    assert!((left_widen(&calibration, 0.6) - 0.5).abs() < 1e-4);

    calibration.eye.widen = false;
    assert_eq!(left_widen(&calibration, 0.9), 0.0);
}

#[test]
fn the_gaze_correction_comes_first() {
    // Property: looking up opens a relaxed lid further. With the lid model that
    // reading is only open, without it the eye seems to widen.
    let model = LidByGaze {
        up: 0.4,
        up_squared: 0.0,
        side: 0.0,
        ..Default::default()
    };
    let up = [0.0, 0.5];

    // Open here is 0.5 * (1 + 0.4 * 0.5) = 0.6.
    let frames = vec![frame(0.6, 0.6, Some(up)); 10];
    let plain = with_wide(calibration(), 0.7);
    let mut corrected = plain.clone();
    corrected
        .items
        .get_mut("gaze")
        .and_then(|item| item.sides.get_mut("left"))
        .expect("gaze")
        .lid_by_gaze = Some(model);

    let (openness, widen) = left_after(&corrected, &frames);
    assert!((openness.centered - 0.5).abs() < 1e-4, "{openness:?}");
    assert!(widen.final_value < 1e-4, "{widen:?}");

    let (_, widen) = left_after(&plain, &frames);
    assert!(widen.final_value > 0.1, "{widen:?}");
}

#[test]
fn looking_down_the_widen_is_against_the_lower_open_level() {
    // Property: a relaxed lid at the open level of a down gaze reads open with no
    // widen, and the same span above it (as a ratio) widens as it would straight ahead.
    // The lid of an eye held wide drops with the gaze too, so its raw level there is
    // what the straight-ahead open level was.
    let model = LidByGaze {
        up: 0.4,
        up_squared: 0.0,
        side: 0.0,
        ..Default::default()
    };
    let down = Some([0.0, -0.5]);
    let mut calibration = with_wide(calibration(), 0.7);
    calibration
        .items
        .get_mut("gaze")
        .and_then(|item| item.sides.get_mut("left"))
        .expect("gaze")
        .lid_by_gaze = Some(model);

    // Open here is 0.5 * (1 - 0.4 * 0.5) = 0.4. At gaze 0.5 the span moves up by
    // 0.08 * 0.25 = 0.02 of open, so the dead zone ends at 0.4 * 1.12 = 0.448 and the
    // widen is full at 0.4 * 1.42 = 0.568.
    let (openness, widen) = left_after(&calibration, &vec![frame(0.4, 0.4, down); 10]);
    assert!((openness.final_value - 1.0).abs() < 1e-4, "{openness:?}");
    assert_eq!(widen.final_value, 0.0);
    assert_eq!(
        left_after(&calibration, &vec![frame(0.43, 0.43, down); 10])
            .1
            .final_value,
        0.0
    );
    assert_eq!(
        left_after(&calibration, &vec![frame(0.57, 0.57, down); 10])
            .1
            .final_value,
        1.0
    );
}

#[test]
fn away_from_the_middle_the_widen_needs_more() {
    // Property: the lid model misses more away from the middle, so the span moves up
    // with the gaze: 0.08 of open per unit past 0.25. A lid a little wide reads as
    // widen straight ahead but not in a corner; a clearly wide lid still does.
    let calibration = with_wide(calibration(), 0.7);
    let widen_at = |lid: f32, gaze: [f32; 2]| {
        left_after(&calibration, &vec![frame(lid, lid, Some(gaze)); 10])
            .1
            .final_value
    };
    let corner = [0.9, 0.9];

    // Straight ahead the span is 0.55 to 0.7; in the corner (gaze 1.27) it moves up by
    // 0.5 * 0.08 * 1.02 = 0.041.
    assert!(widen_at(0.6, [0.0, 0.0]) > 0.2);
    assert!(widen_at(0.6, corner) < 0.05);
    assert_eq!(widen_at(0.75, corner), 1.0);
}

#[test]
fn the_widen_starts_above_the_relaxed_ceiling() {
    // Property: the widen never starts below what a relaxed open eye reached in the
    // eyelid job, whatever the dead zone; with a ceiling at or past wide the span is
    // still 3% of open wide.
    let mut calibration = with_wide(calibration(), 0.7);
    calibration.eye.widen_dead_zone = 0.0;
    let set_ceiling = |calibration: &mut Calibration, ceiling: f32| {
        for side in ["left", "right"] {
            calibration
                .items
                .get_mut("eyelid")
                .and_then(|item| item.sides.get_mut(side))
                .expect("side")
                .open_ceiling = Some(ceiling);
        }
    };

    assert!(left_widen(&calibration, 0.55) > 0.1);

    set_ceiling(&mut calibration, 0.56);
    assert_eq!(left_widen(&calibration, 0.55), 0.0);
    assert!((left_widen(&calibration, 0.63) - 0.5).abs() < 1e-4);

    set_ceiling(&mut calibration, 0.8);
    assert_eq!(left_widen(&calibration, 0.8), 0.0);
    assert_eq!(left_widen(&calibration, 0.815), 1.0);
}

#[test]
fn the_widen_is_there_exactly_when_its_openness_is() {
    // Property: the source's mask doesn't list the widen; it follows its openness.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = calibration();
    let left = |axis: &str| AxisKey::new("eyelid", "left", axis);
    let active = |engine: &mut Engine| {
        let out = engine.tick(0.0, &calibration);

        out.get(&left("widen")).expect("widen").active
    };

    engine.set_active(Some(&BTreeSet::from([left("openness")])));
    assert!(active(&mut engine));

    engine.set_active(Some(&BTreeSet::from([AxisKey::new("gaze", "left", "x")])));
    assert!(!active(&mut engine));
}

#[test]
fn a_widen_sample_from_a_source_is_ignored() {
    // Property: the widen comes from the openness only, never from a frame.
    let calibration = with_wide(calibration(), 0.7);
    let mut stray = frame(0.5, 0.5, None);
    stray.set("eyelid", "left", "widen", 1.0);

    assert_eq!(left_after(&calibration, &[stray]).1.final_value, 0.0);
}

#[test]
fn left_right_sync_blends_the_widen() {
    // Property: with full sync, one wide eye and one open eye meet half way.
    let mut calibration = with_wide(calibration(), 0.7);
    calibration.items.get_mut("eyelid").expect("eyelid").lr_sync = 1.0;

    let mut engine = Engine::new(&Layout::embedded());
    engine.ingest(&frame(0.7, 0.5, None), 0.0, &calibration);
    let out = engine.tick(0.0, &calibration);
    let widen = |side: &str| {
        out.get(&AxisKey::new("eyelid", side, "widen"))
            .expect("widen")
            .final_value
    };

    assert!((widen("left") - 0.5).abs() < 1e-4);
    assert!((widen("right") - 0.5).abs() < 1e-4);
}

#[test]
fn noise_around_the_dead_zone_end_is_not_widen() {
    // Property: the step comes after the filter, so a lid flickering across the dead
    // zone's end (0.55) averages to an openness below it, and gives no widen. A step
    // before the filter would average 0 and 0.1 to about 0.05.
    let mut calibration = with_wide(calibration(), 0.7);
    calibration.global.filter_defaults = FilterSettings {
        mode: FilterMode::Smooth,
        tuning: FilterTuning::Strength { value: 1.0 },
    };

    let frames: Vec<RawFrame> = (0..240)
        .map(|k| {
            let lid = if k % 2 == 0 { 0.5 } else { 0.58 };

            frame(lid, lid, None)
        })
        .collect();
    let (_, widen) = left_after(&calibration, &frames);

    assert!(widen.final_value < 0.01, "{widen:?}");
}
