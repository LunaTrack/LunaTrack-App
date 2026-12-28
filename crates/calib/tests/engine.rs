//! The engine pipeline: filter, center, map, clamp and left/right sync.

use std::collections::BTreeSet;

use calib::{
    AxisKey, Calibration, Engine, FilterMode, FilterSettings, FilterTuning, Layout, MapMode,
    MaxDivergence, Point, RawFrame,
};

fn key(item: &str, side: &str, axis: &str) -> AxisKey {
    AxisKey::new(item, side, axis)
}

/// A calibration where every axis uses the pass-through filter, so the
/// pipeline can be checked without filter dynamics.
fn unfiltered() -> Calibration {
    let mut calibration = Calibration::default();

    calibration.global.filter_defaults = FilterSettings {
        mode: FilterMode::None,
        tuning: FilterTuning::Strength { value: 0.5 },
    };

    calibration.resolve(&Layout::embedded())
}

/// Gaze on x with both eyes open. Open lids keep the eye stage from acting on the
/// gaze, which these tests check on its own.
fn gaze_frame(left_x: f32, right_x: f32) -> RawFrame {
    let mut frame = RawFrame::new();

    frame.set("gaze", "left", "x", left_x);
    frame.set("gaze", "right", "x", right_x);
    frame.set("eyelid", "left", "openness", 1.0);
    frame.set("eyelid", "right", "openness", 1.0);
    frame
}

/// Eyelid openness of both eyes, for the tests of the left/right blend.
fn lid_frame(left: f32, right: f32) -> RawFrame {
    let mut frame = RawFrame::new();

    frame.set("eyelid", "left", "openness", left);
    frame.set("eyelid", "right", "openness", right);
    frame
}

#[test]
fn pipeline_stages_are_reported() {
    // Property: raw, centered, mapped and value follow raw -> minus center ->
    // map -> filter -> clamp for a centerable axis.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    {
        let x = calibration
            .items
            .get_mut("gaze")
            .and_then(|i| i.sides.get_mut("left"))
            .and_then(|s| s.axes.get_mut("x"))
            .expect("axis");

        x.center = 0.2;
        x.range = [-0.5, 0.5];
        x.clamp = [-0.8, 0.8];
    }

    engine.ingest(&gaze_frame(0.3, 0.3), 0.0, &calibration);
    let out = engine.tick(0.0, &calibration);
    let x = out.get(&key("gaze", "left", "x")).expect("output");

    assert_eq!(x.raw, 0.3);
    assert!((x.centered - 0.1).abs() < 1e-6);
    assert!((x.mapped - 0.2).abs() < 1e-6);
    assert!((x.value - 0.2).abs() < 1e-6);

    // Past the range end the clamp takes over; it shapes the final value only.
    engine.ingest(&gaze_frame(0.9, 0.9), 0.1, &calibration);
    let out = engine.tick(0.1, &calibration);
    let x = out.get(&key("gaze", "left", "x")).expect("output");
    assert!(x.value > 0.8);
    assert_eq!(x.final_value, 0.8);

    // The right eye has the default center of 0.
    assert_eq!(
        out.get(&key("gaze", "right", "x"))
            .expect("output")
            .centered,
        0.9
    );
}

#[test]
fn non_centerable_axes_skip_the_center() {
    // Property: the center offset only applies to centerable axes.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    calibration
        .items
        .get_mut("eyelid")
        .expect("item")
        .sides
        .get_mut("left")
        .expect("side")
        .axes
        .get_mut("openness")
        .expect("axis")
        .center = 0.5;

    let mut frame = RawFrame::new();
    frame.set("eyelid", "left", "openness", 0.6);
    engine.ingest(&frame, 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);
    let lid = out.get(&key("eyelid", "left", "openness")).expect("output");

    assert_eq!(lid.centered, 0.6);
}

#[test]
fn graph_mode_uses_the_curve() {
    // Property: in graph mode the value follows the curve, not the range.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    {
        let side = calibration
            .items
            .get_mut("gaze")
            .and_then(|i| i.sides.get_mut("left"))
            .expect("side");

        side.mode = MapMode::Graph;
        side.axes.get_mut("x").expect("axis").curve = vec![
            Point::new(-1.0, 0.0),
            Point::new(0.0, 0.5),
            Point::new(1.0, 0.5),
        ];
    }

    engine.ingest(&gaze_frame(-1.0, 0.0), 0.0, &calibration);
    let out = engine.tick(0.0, &calibration);

    assert_eq!(
        out.get(&key("gaze", "left", "x")).expect("output").value,
        0.0
    );
    // The right side stays in simple mode.
    assert_eq!(
        out.get(&key("gaze", "right", "x")).expect("output").value,
        0.0
    );

    engine.ingest(&gaze_frame(0.7, 0.7), 0.1, &calibration);
    let out = engine.tick(0.1, &calibration);
    assert!((out.get(&key("gaze", "left", "x")).expect("output").value - 0.5).abs() < 1e-6);
}

#[test]
fn lr_sync_blends_toward_the_mean() {
    // Property: final = lerp(value, mean(left, right), sync); sync 0 keeps
    // the values and sync 1 gives both sides the mean. Eyelids carry the blend,
    // because gaze never gets L/R sync.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();
    let (left, right) = (
        key("eyelid", "left", "openness"),
        key("eyelid", "right", "openness"),
    );

    engine.ingest(&lid_frame(0.6, 0.2), 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);
    let (l, r) = (out.get(&left).expect("l"), out.get(&right).expect("r"));
    assert_eq!((l.final_value, r.final_value), (0.6, 0.2));

    calibration.items.get_mut("eyelid").expect("item").lr_sync = 0.5;
    let out = engine.tick(0.01, &calibration);
    let (l, r) = (out.get(&left).expect("l"), out.get(&right).expect("r"));
    assert!((l.final_value - 0.5).abs() < 1e-6 && (r.final_value - 0.3).abs() < 1e-6);
    assert_eq!(l.value, 0.6);

    calibration.items.get_mut("eyelid").expect("item").lr_sync = 1.0;
    let out = engine.tick(0.02, &calibration);
    let (l, r) = (out.get(&left).expect("l"), out.get(&right).expect("r"));
    assert!((l.final_value - 0.4).abs() < 1e-6 && (r.final_value - 0.4).abs() < 1e-6);
}

#[test]
fn gaze_never_gets_lr_sync() {
    // Property: the gaze item ignores its sync value, because the eye stage owns
    // the blend between the eyes.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    // Inside the divergence limits, so only the sync could change the values.
    calibration.items.get_mut("gaze").expect("gaze").lr_sync = 1.0;
    engine.ingest(&gaze_frame(0.3, 0.25), 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);
    let (l, r) = (
        out.get(&key("gaze", "left", "x")).expect("l"),
        out.get(&key("gaze", "right", "x")).expect("r"),
    );
    assert_eq!((l.final_value, r.final_value), (0.3, 0.25));
}

#[test]
fn single_sided_items_ignore_sync() {
    // Property: items without two sides always have final == value.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = unfiltered();
    let mut frame = RawFrame::new();

    frame.set("jaw_x", "center", "x", 0.4);
    engine.ingest(&frame, 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);
    let jaw = out.get(&key("jaw_x", "center", "x")).expect("output");

    assert_eq!(jaw.final_value, jaw.value);
}

#[test]
fn filter_changes_rebuild_without_a_jump() {
    // Property: switching an axis' filter mid-stream keeps the output at the
    // last input instead of dropping to 0, and inherit follows the default.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    engine.ingest(&gaze_frame(0.5, 0.5), 0.0, &calibration);
    assert_eq!(
        engine
            .tick(0.0, &calibration)
            .get(&key("gaze", "left", "x"))
            .expect("o")
            .value,
        0.5
    );

    // The global default becomes smoothing; inheriting axes rebuild.
    calibration.global.filter_defaults.mode = FilterMode::Smooth;
    let out = engine.tick(0.016, &calibration);
    let value = out.get(&key("gaze", "left", "x")).expect("o").value;
    assert!((value - 0.5).abs() < 1e-4, "{value}");

    // An explicit axis setting beats the default.
    calibration
        .items
        .get_mut("gaze")
        .and_then(|i| i.sides.get_mut("left"))
        .and_then(|s| s.axes.get_mut("x"))
        .expect("axis")
        .filter
        .mode = FilterMode::None;
    engine.ingest(&gaze_frame(0.9, 0.9), 0.02, &calibration);
    let out = engine.tick(0.02, &calibration);
    assert_eq!(out.get(&key("gaze", "left", "x")).expect("o").value, 0.9);
    assert!(out.get(&key("gaze", "right", "x")).expect("o").value < 0.9);
}

#[test]
fn outputs_are_addressable_by_item() {
    // Property: the item view yields exactly that item's axes, and unknown
    // items or keys yield nothing.
    let mut engine = Engine::new(&Layout::embedded());
    let out = engine.tick(0.0, &unfiltered());

    assert_eq!(out.item("gaze").count(), 4);
    assert_eq!(out.item("eyelid").count(), 4);
    assert_eq!(out.item("missing").count(), 0);
    assert!(out.item("gaze").all(|(k, _)| k.item == "gaze"));
    assert_eq!(
        out.len(),
        Layout::embedded()
            .items()
            .map(|item| item.sides.len() * item.axes.len())
            .sum::<usize>()
    );
    assert!(out.get(&key("gaze", "left", "q")).is_none());

    let json = serde_json::to_value(out.get(&key("gaze", "left", "x")).expect("o")).expect("json");
    assert!(json.get("final").is_some() && json.get("raw").is_some());
}

#[test]
fn unknown_raw_keys_are_ignored() {
    // Property: samples for axes outside the layout do no harm.
    let mut engine = Engine::new(&Layout::embedded());
    let mut frame = RawFrame::new();

    frame.set("ghost", "a", "b", 1.0);
    engine.ingest(&frame, 0.0, &unfiltered());

    let out = engine.tick(0.0, &unfiltered());

    assert!(out.get(&key("ghost", "a", "b")).is_none());
}

#[test]
fn clamp_applies_after_the_blend() {
    // Property: with L/R sync the final value still stays inside each side's
    // own clamp, even when the other side is allowed further.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    {
        let item = calibration.items.get_mut("eyelid").expect("item");
        item.lr_sync = 1.0;
        item.sides
            .get_mut("left")
            .and_then(|s| s.axes.get_mut("openness"))
            .expect("axis")
            .clamp = [0.0, 0.3];
    }

    engine.ingest(&lid_frame(0.2, 0.8), 0.0, &calibration);
    let out = engine.tick(0.0, &calibration);
    let (l, r) = (
        out.get(&key("eyelid", "left", "openness")).expect("l"),
        out.get(&key("eyelid", "right", "openness")).expect("r"),
    );

    // The mean is 0.5: the right side reaches it, the left stops at its clamp.
    assert!((r.final_value - 0.5).abs() < 1e-6);
    assert_eq!(l.final_value, 0.3);
}

#[test]
fn clamped_is_the_side_alone() {
    // Property: `clamped` is this side's mapped value inside its own clamp,
    // untouched by the L/R blend, while `final` is blended and clamped.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    {
        let item = calibration.items.get_mut("eyelid").expect("item");
        item.lr_sync = 1.0;
        item.sides
            .get_mut("left")
            .and_then(|s| s.axes.get_mut("openness"))
            .expect("axis")
            .clamp = [0.0, 0.4];
    }

    engine.ingest(&lid_frame(0.6, 0.0), 0.0, &calibration);
    let out = engine.tick(0.0, &calibration);
    let left = out.get(&key("eyelid", "left", "openness")).expect("l");

    // The mean is 0.3, which is inside the clamp, so the blend isn't cut at 0.4.
    assert_eq!(left.value, 0.6);
    assert!((left.final_value - 0.3).abs() < 1e-6);
}

/// Every axis of the embedded layout except `without`.
fn all_except(without: &[AxisKey]) -> BTreeSet<AxisKey> {
    let mut engine = Engine::new(&Layout::embedded());
    let out = engine.tick(0.0, &unfiltered());

    out.iter()
        .map(|(key, _)| key.clone())
        .filter(|key| !without.contains(key))
        .collect()
}

#[test]
fn axes_are_active_unless_a_mask_says_otherwise() {
    // Property: without a mask everything counts as provided, and a mask marks
    // exactly the axes it leaves out, in the JSON the UI reads too.
    let mut engine = Engine::new(&Layout::embedded());
    let off = key("gaze", "right", "x");

    assert!(
        engine
            .tick(0.0, &unfiltered())
            .iter()
            .all(|(_, o)| o.active)
    );

    engine.set_active(Some(&all_except(std::slice::from_ref(&off))));
    let out = engine.tick(0.0, &unfiltered());

    assert!(!out.get(&off).expect("off").active);
    assert!(out.get(&key("gaze", "left", "x")).expect("on").active);

    let json = serde_json::to_value(out.get(&off).expect("off")).expect("json");
    assert_eq!(json["active"], false);

    engine.set_active(None);
    assert!(
        engine
            .tick(0.0, &unfiltered())
            .iter()
            .all(|(_, o)| o.active)
    );
}

#[test]
fn an_inactive_side_stays_out_of_the_blend() {
    // Property: at full L/R sync the live side keeps its own value instead of
    // moving toward the frozen one, and the blend returns with both sides.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();
    let (left, right) = (
        key("eyelid", "left", "openness"),
        key("eyelid", "right", "openness"),
    );

    calibration.items.get_mut("eyelid").expect("eyelid").lr_sync = 1.0;
    engine.ingest(&lid_frame(0.2, 0.6), 0.0, &calibration);

    let out = engine.tick(0.0, &calibration);
    assert!((out.get(&left).expect("l").final_value - 0.4).abs() < 1e-6);

    engine.set_active(Some(&all_except(std::slice::from_ref(&right))));
    let out = engine.tick(0.1, &calibration);
    assert!((out.get(&left).expect("l").final_value - 0.2).abs() < 1e-6);

    engine.set_active(None);
    engine.ingest(&lid_frame(0.2, 0.6), 0.2, &calibration);
    let out = engine.tick(0.2, &calibration);
    assert!((out.get(&left).expect("l").final_value - 0.4).abs() < 1e-6);
}

#[test]
fn an_inactive_axis_ignores_samples() {
    // Property: nothing changes an axis while its source doesn't provide it, so
    // the values it holds are the ones it had when it went away.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = unfiltered();
    let off = key("gaze", "left", "x");

    engine.ingest(&gaze_frame(0.3, 0.0), 0.0, &calibration);
    engine.set_active(Some(&all_except(std::slice::from_ref(&off))));
    engine.ingest(&gaze_frame(0.9, 0.0), 0.1, &calibration);

    let out = engine.tick(0.1, &unfiltered());
    assert!((out.get(&off).expect("off").value - 0.3).abs() < 1e-6);
}

#[test]
fn a_returning_axis_starts_from_a_clean_filter() {
    // Property: an axis that comes back doesn't show its old value before its
    // first new sample, and its first sample isn't blended with the old one.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = Calibration::default().resolve(&Layout::embedded());
    let axis = key("gaze", "left", "x");

    for k in 0..30 {
        let t = f64::from(k) / 30.0;

        engine.ingest(&gaze_frame(0.8, 0.0), t, &calibration);
        engine.tick(t, &calibration);
    }

    engine.set_active(Some(&all_except(std::slice::from_ref(&axis))));
    engine.tick(1.0, &calibration);
    engine.set_active(None);

    assert_eq!(
        engine.tick(2.0, &calibration).get(&axis).expect("a").value,
        0.0
    );

    engine.ingest(&gaze_frame(-0.5, 0.0), 2.1, &calibration);
    let out = engine.tick(2.1, &calibration);
    assert!((out.get(&axis).expect("a").value + 0.5).abs() < 1e-6);
}

#[test]
fn reset_item_forgets_only_that_item() {
    // Property: after a reset a rebuilt filter has no old value to replay, and
    // other items keep theirs.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = unfiltered();
    let mut frame = gaze_frame(0.7, 0.7);

    frame.set("eyelid", "left", "openness", 0.6);
    engine.ingest(&frame, 0.0, &calibration);
    engine.reset_item("gaze");

    let out = engine.tick(0.0, &unfiltered());
    assert_eq!(out.get(&key("gaze", "left", "x")).expect("g").value, 0.0);
    assert!(
        (out.get(&key("eyelid", "left", "openness"))
            .expect("e")
            .value
            - 0.6)
            .abs()
            < 1e-6
    );

    engine.reset_all();
    let out = engine.tick(0.0, &unfiltered());
    assert_eq!(
        out.get(&key("eyelid", "left", "openness"))
            .expect("e")
            .value,
        0.0
    );
}

/// The eyelid item with full L/R sync and max divergence on or off.
fn divergence_calibration(enabled: bool) -> Calibration {
    let mut calibration = unfiltered();
    let item = calibration.items.get_mut("eyelid").expect("eyelid");

    item.lr_sync = 1.0;
    item.max_divergence = MaxDivergence {
        enabled,
        value: 0.3,
    };

    calibration
}

/// The final values of the eyelid pair in one tick.
fn lid_finals(
    engine: &mut Engine,
    calibration: &Calibration,
    t: f64,
    frame: &RawFrame,
) -> (f32, f32) {
    engine.ingest(frame, t, calibration);

    let out = engine.tick(t, calibration);
    let left = out.get(&key("eyelid", "left", "openness")).expect("l");
    let right = out.get(&key("eyelid", "right", "openness")).expect("r");

    (left.final_value, right.final_value)
}

#[test]
fn a_wink_is_not_blended_on_the_tick_the_gap_opens() {
    // Property: with max divergence on, a gap past the value drops the blend at once,
    // so the closed eye is not pulled toward the open one.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = divergence_calibration(true);

    lid_finals(&mut engine, &calibration, 0.0, &lid_frame(0.5, 0.5));
    let (left, right) = lid_finals(&mut engine, &calibration, 0.1, &lid_frame(0.1, 0.9));

    assert!((left - 0.1).abs() < 1e-6 && (right - 0.9).abs() < 1e-6);
}

#[test]
fn a_small_difference_is_still_blended() {
    // Property: a gap at or below half the value blends fully, as before.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = divergence_calibration(true);

    let (left, right) = lid_finals(&mut engine, &calibration, 0.0, &lid_frame(0.4, 0.5));

    assert!((left - 0.45).abs() < 1e-6 && (right - 0.45).abs() < 1e-6);
}

#[test]
fn the_blend_comes_back_on_its_time_constant() {
    // Property: after a wink the weight rises by 1 - exp(-dt / 0.2) per tick. A gap
    // that is small again blends the sides more and more over about a fifth of a second.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = divergence_calibration(true);

    lid_finals(&mut engine, &calibration, 0.0, &lid_frame(0.4, 0.5));
    lid_finals(&mut engine, &calibration, 0.1, &lid_frame(0.1, 0.9));

    let rise = 1.0 - (-0.2_f64 / 0.2).exp();
    let after_first = rise as f32;
    let after_second = after_first + (1.0 - after_first) * after_first;

    // The left side moves from 0.4 toward the mean 0.45 by the weight.
    let (left, _) = lid_finals(&mut engine, &calibration, 0.3, &lid_frame(0.4, 0.5));
    assert!((left - (0.4 + 0.05 * after_first)).abs() < 1e-4, "{left}");

    let (left, _) = lid_finals(&mut engine, &calibration, 0.5, &lid_frame(0.4, 0.5));
    assert!((left - (0.4 + 0.05 * after_second)).abs() < 1e-4, "{left}");
}

#[test]
fn reset_item_brings_the_blend_back_at_once() {
    // Property: reset_item sets the item's weights to 1, so the blend is whole on the
    // next tick instead of rising from the wink.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = divergence_calibration(true);

    lid_finals(&mut engine, &calibration, 0.0, &lid_frame(0.4, 0.5));
    lid_finals(&mut engine, &calibration, 0.1, &lid_frame(0.1, 0.9));
    engine.reset_item("eyelid");

    let (left, right) = lid_finals(&mut engine, &calibration, 0.2, &lid_frame(0.4, 0.5));

    assert!((left - 0.45).abs() < 1e-6 && (right - 0.45).abs() < 1e-6);
}

#[test]
fn disabled_max_divergence_keeps_the_full_blend() {
    // Property: off, a wink is blended to the mean as it always was.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = divergence_calibration(false);

    let (left, right) = lid_finals(&mut engine, &calibration, 0.0, &lid_frame(0.1, 0.9));

    assert!((left - 0.5).abs() < 1e-6 && (right - 0.5).abs() < 1e-6);
}

#[test]
fn the_filter_works_in_output_units() {
    // Property: the filter runs after the map, so a raw scale ten times smaller
    // with a range ten times smaller gives the same smoothed output.
    let run = |scale: f32| {
        let mut engine = Engine::new(&Layout::embedded());
        let mut calibration = Calibration::default().resolve(&Layout::embedded());

        calibration
            .items
            .get_mut("gaze")
            .and_then(|i| i.sides.get_mut("left"))
            .and_then(|s| s.axes.get_mut("x"))
            .expect("axis")
            .range = [-scale, scale];

        let mut values = Vec::new();
        for k in 0..30 {
            let t = f64::from(k) / 60.0;
            let raw = if k < 10 { 0.0 } else { 0.5 * scale };

            engine.ingest(&gaze_frame(raw, 0.0), t, &calibration);
            values.push(
                engine
                    .tick(t, &calibration)
                    .get(&key("gaze", "left", "x"))
                    .expect("x")
                    .value,
            );
        }

        values
    };

    let wide = run(1.0);
    let narrow = run(0.1);

    // The step is smoothed, not passed through.
    assert!(wide[10] > 0.0 && wide[10] < 0.5, "{}", wide[10]);
    for (a, b) in wide.iter().zip(&narrow) {
        assert!((a - b).abs() < 1e-4, "{a} vs {b}");
    }
}

#[test]
fn eyelids_use_the_fast_curve() {
    // Property: at the same strength the lid follows a blink sooner than a
    // gaze axis follows the same step.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = Calibration::default().resolve(&Layout::embedded());
    let mut lid = 0.0;
    let mut gaze = 0.0;

    for k in 0..8 {
        let t = f64::from(k) / 60.0;
        let value = if k < 4 { 1.0 } else { 0.0 };
        let mut frame = gaze_frame(value, value);

        frame.set("eyelid", "left", "openness", value);
        engine.ingest(&frame, t, &calibration);

        let out = engine.tick(t, &calibration);
        lid = out
            .get(&key("eyelid", "left", "openness"))
            .expect("lid")
            .value;
        gaze = out.get(&key("gaze", "left", "x")).expect("gaze").value;
    }

    assert!(lid < gaze, "lid {lid}, gaze {gaze}");
}
