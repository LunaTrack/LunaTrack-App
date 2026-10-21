//! The engine pipeline: filter, center, map, clamp and left/right sync.

use calib::{
    AxisKey, Calibration, Engine, FilterMode, FilterSettings, FilterTuning, Layout, MapMode, Point,
    RawFrame,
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

fn gaze_frame(left_x: f32, right_x: f32) -> RawFrame {
    let mut frame = RawFrame::new();

    frame.set("gaze", "left", "x", left_x);
    frame.set("gaze", "right", "x", right_x);
    frame
}

#[test]
fn pipeline_stages_are_reported() {
    // Property: filtered, centered and value follow raw -> minus center ->
    // map -> clamp for a centerable axis.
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

    engine.ingest(&gaze_frame(0.3, 0.3), 0.0);
    let out = engine.tick(0.0, &calibration);
    let x = out.get(&key("gaze", "left", "x")).expect("output");

    assert_eq!(x.filtered, 0.3);
    assert!((x.centered - 0.1).abs() < 1e-6);
    assert!((x.value - 0.2).abs() < 1e-6);

    // Past the range end the clamp takes over; it shapes the final value only.
    engine.ingest(&gaze_frame(0.9, 0.9), 0.1);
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
    engine.ingest(&frame, 0.0);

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

    engine.ingest(&gaze_frame(-1.0, 0.0), 0.0);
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

    engine.ingest(&gaze_frame(0.7, 0.7), 0.1);
    let out = engine.tick(0.1, &calibration);
    assert!((out.get(&key("gaze", "left", "x")).expect("output").value - 0.5).abs() < 1e-6);
}

#[test]
fn lr_sync_blends_toward_the_mean() {
    // Property: final = lerp(value, mean(left, right), sync); sync 0 keeps
    // the values and sync 1 gives both sides the mean.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    engine.ingest(&gaze_frame(0.6, -0.2), 0.0);

    let out = engine.tick(0.0, &calibration);
    let (l, r) = (
        out.get(&key("gaze", "left", "x")).expect("l"),
        out.get(&key("gaze", "right", "x")).expect("r"),
    );
    assert_eq!((l.final_value, r.final_value), (0.6, -0.2));

    calibration.items.get_mut("gaze").expect("item").lr_sync = 0.5;
    let out = engine.tick(0.01, &calibration);
    let (l, r) = (
        out.get(&key("gaze", "left", "x")).expect("l"),
        out.get(&key("gaze", "right", "x")).expect("r"),
    );
    assert!((l.final_value - 0.4).abs() < 1e-6 && (r.final_value - 0.0).abs() < 1e-6);
    assert_eq!(l.value, 0.6);

    calibration.items.get_mut("gaze").expect("item").lr_sync = 1.0;
    let out = engine.tick(0.02, &calibration);
    let (l, r) = (
        out.get(&key("gaze", "left", "x")).expect("l"),
        out.get(&key("gaze", "right", "x")).expect("r"),
    );
    assert!((l.final_value - 0.2).abs() < 1e-6 && (r.final_value - 0.2).abs() < 1e-6);
}

#[test]
fn single_sided_items_ignore_sync() {
    // Property: items without two sides always have final == value.
    let mut engine = Engine::new(&Layout::embedded());
    let calibration = unfiltered();
    let mut frame = RawFrame::new();

    frame.set("jaw_x", "center", "x", 0.4);
    engine.ingest(&frame, 0.0);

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

    engine.ingest(&gaze_frame(0.5, 0.5), 0.0);
    assert_eq!(
        engine
            .tick(0.0, &calibration)
            .get(&key("gaze", "left", "x"))
            .expect("o")
            .filtered,
        0.5
    );

    // The global default becomes smoothing; inheriting axes rebuild.
    calibration.global.filter_defaults.mode = FilterMode::Smooth;
    let out = engine.tick(0.016, &calibration);
    let filtered = out.get(&key("gaze", "left", "x")).expect("o").filtered;
    assert!((filtered - 0.5).abs() < 1e-4, "{filtered}");

    // An explicit axis setting beats the default.
    calibration
        .items
        .get_mut("gaze")
        .and_then(|i| i.sides.get_mut("left"))
        .and_then(|s| s.axes.get_mut("x"))
        .expect("axis")
        .filter
        .mode = FilterMode::None;
    engine.ingest(&gaze_frame(0.9, 0.9), 0.02);
    let out = engine.tick(0.02, &calibration);
    assert_eq!(out.get(&key("gaze", "left", "x")).expect("o").filtered, 0.9);
    assert!(out.get(&key("gaze", "right", "x")).expect("o").filtered < 0.9);
}

#[test]
fn outputs_are_addressable_by_item() {
    // Property: the item view yields exactly that item's axes, and unknown
    // items or keys yield nothing.
    let mut engine = Engine::new(&Layout::embedded());
    let out = engine.tick(0.0, &unfiltered());

    assert_eq!(out.item("gaze").count(), 4);
    assert_eq!(out.item("eyelid").count(), 2);
    assert_eq!(out.item("missing").count(), 0);
    assert!(out.item("gaze").all(|(k, _)| k.item == "gaze"));
    assert_eq!(out.len(), 4 + 2 + 3);
    assert!(out.get(&key("gaze", "left", "q")).is_none());

    let json = serde_json::to_value(out.get(&key("gaze", "left", "x")).expect("o")).expect("json");
    assert!(json.get("final").is_some() && json.get("filtered").is_some());
}

#[test]
fn unknown_raw_keys_are_ignored() {
    // Property: samples for axes outside the layout do no harm.
    let mut engine = Engine::new(&Layout::embedded());
    let mut frame = RawFrame::new();

    frame.set("ghost", "a", "b", 1.0);
    engine.ingest(&frame, 0.0);

    assert_eq!(engine.tick(0.0, &unfiltered()).len(), 9);
}

#[test]
fn clamp_applies_after_the_blend() {
    // Property: with L/R sync the final value still stays inside each side's
    // own clamp, even when the other side is allowed further.
    let mut engine = Engine::new(&Layout::embedded());
    let mut calibration = unfiltered();

    {
        let item = calibration.items.get_mut("gaze").expect("item");
        item.lr_sync = 1.0;
        item.sides
            .get_mut("left")
            .and_then(|s| s.axes.get_mut("x"))
            .expect("axis")
            .clamp = [-1.0, 0.3];
    }

    engine.ingest(&gaze_frame(0.2, 0.8), 0.0);
    let out = engine.tick(0.0, &calibration);
    let (l, r) = (
        out.get(&key("gaze", "left", "x")).expect("l"),
        out.get(&key("gaze", "right", "x")).expect("r"),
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
        let item = calibration.items.get_mut("gaze").expect("item");
        item.lr_sync = 1.0;
        item.sides
            .get_mut("left")
            .and_then(|s| s.axes.get_mut("x"))
            .expect("axis")
            .clamp = [-1.0, 0.3];
    }

    engine.ingest(&gaze_frame(0.6, -0.2), 0.0);
    let out = engine.tick(0.0, &calibration);
    let left = out.get(&key("gaze", "left", "x")).expect("l");

    assert_eq!(left.value, 0.6);
    assert_eq!(left.clamped, 0.3);
    assert!((left.final_value - 0.2).abs() < 1e-6);
}
