//! Recenter, look-around, eyelid and expression jobs.

use std::collections::BTreeSet;

use calib::jobs::EXPRESSION_SEC;
use calib::{
    Action, AutoMethod, AxisKey, Calibration, Domain, Engine, FilterMode, FilterSettings,
    FilterTuning, ItemCalib, Job, JobError, JobKind, JobPhase, JobResult, JobStep, Layout,
    RawFrame,
};

const RATE: f64 = 60.0;

/// Everything needed to drive a job against the embedded layout.
struct Rig {
    layout: Layout,
    engine: Engine,
    calibration: Calibration,
}

impl Rig {
    fn new() -> Self {
        let layout = Layout::embedded();
        let mut calibration = Calibration::default();

        // Unfiltered, so the job sees exactly what the test feeds in.
        calibration.global.filter_defaults = FilterSettings {
            mode: FilterMode::None,
            tuning: FilterTuning::Strength { value: 0.5 },
        };
        calibration.global.recenter_delay_sec = 2.0;
        calibration.global.auto_calibrate_sec = 10.0;

        Self {
            engine: Engine::new(&layout),
            calibration: calibration.resolve(&layout),
            layout,
        }
    }

    /// Runs a job on the gaze item to its end, feeding `signal(t)` to every gaze axis.
    fn run(&mut self, kind: JobKind, signal: impl Fn(f64) -> f32) -> (JobStep, Vec<JobStep>) {
        self.run_item("gaze", kind, signal)
    }

    /// Runs a job on `id` to its end, feeding `signal(t)` to every axis of the item.
    /// Returns the final step and the running steps before it.
    fn run_item(
        &mut self,
        id: &str,
        kind: JobKind,
        signal: impl Fn(f64) -> f32,
    ) -> (JobStep, Vec<JobStep>) {
        let item = self.layout.item(id).expect("item").clone();
        let base = self.calibration.items[id].clone();
        let mut job = Job::start(kind, &item, &base, &self.calibration.global, 0.0).expect("start");
        let mut steps = Vec::new();

        for k in 0..2000 {
            let t = f64::from(k) / RATE;
            let mut frame = RawFrame::new();

            for side in &item.sides {
                for axis in &item.axes {
                    frame.set(id, &side.id, &axis.id, signal(t));
                }
            }
            self.engine.ingest(&frame, t, &self.calibration);

            let outputs = self.engine.tick(t, &self.calibration);
            let step = job.advance(t, &outputs);

            if matches!(step, JobStep::Running(_)) {
                steps.push(step);
            } else {
                return (step, steps);
            }
        }

        panic!("job never finished");
    }
}

fn done(step: JobStep) -> ItemCalib {
    done_result(step).calib
}

fn done_result(step: JobStep) -> JobResult {
    match step {
        JobStep::Done(result) => result,
        other => panic!("expected Done, got {other:?}"),
    }
}

fn failure(step: JobStep) -> String {
    match step {
        JobStep::Failed { message } => message,
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn recenter_zeroes_the_centered_value() {
    // Property: after recentering on a steady gaze, that gaze reads as 0
    // centered, and the other settings of the item stay untouched.
    let mut rig = Rig::new();
    let (step, _) = rig.run(JobKind::Recenter, |_| 0.13);
    let calib = done(step);

    let left = &calib.sides["left"].axes["x"];
    assert!((left.center - 0.13).abs() < 1e-6);
    assert_eq!(left.range, [-1.0, 1.0]);

    // Every axis of every side saw the same signal.
    assert!((calib.sides["left"].axes["y"].center - 0.13).abs() < 1e-6);
    assert!((calib.sides["right"].axes["x"].center - 0.13).abs() < 1e-6);

    rig.calibration.items.insert("gaze".to_owned(), calib);
    let mut frame = RawFrame::new();
    frame.set("gaze", "left", "x", 0.13);
    rig.engine.ingest(&frame, 100.0, &rig.calibration);
    let out = rig.engine.tick(100.0, &rig.calibration);
    let centered = out
        .get(&calib::AxisKey::new("gaze", "left", "x"))
        .expect("o")
        .centered;

    assert!(centered.abs() < 1e-6);
}

#[test]
fn recenter_takes_the_median_of_the_final_window_and_reports_progress() {
    // Property: only the last second counts, as a median, so a blink in it doesn't
    // pull the center; the countdown phase precedes the recording phase, and the
    // remaining time shrinks to the delay.
    let mut rig = Rig::new();
    let (step, running) = rig.run(JobKind::Recenter, |t| match t {
        t if t < 1.0 => 0.9,
        t if (1.4..1.55).contains(&t) => -0.8,
        _ => 0.1,
    });
    let calib = done(step);

    assert!((calib.sides["left"].axes["x"].center - 0.1).abs() < 1e-6);

    let status = |s: &JobStep| match s {
        JobStep::Running(status) => status.clone(),
        other => panic!("{other:?}"),
    };
    let first = status(&running[0]);
    let last = status(running.last().expect("steps"));

    assert_eq!(first.phase, JobPhase::Countdown);
    assert_eq!(first.item, "gaze");
    assert!(first.remaining_ms > 1900 && first.remaining_ms <= 2000);
    assert_eq!(last.phase, JobPhase::Recording);
    assert!(last.remaining_ms <= 1000);
    assert!(
        running
            .windows(2)
            .all(|w| status(&w[1]).remaining_ms <= status(&w[0]).remaining_ms)
    );

    // The countdown ends when recording starts, 1 s before the job ends.
    assert!(first.phase_remaining_ms > 900 && first.phase_remaining_ms <= 1000);
    assert_eq!(last.phase_remaining_ms, last.remaining_ms);
}

#[test]
fn look_around_measures_median_and_percentiles() {
    // Property: the new center is the median and the range the 2nd/98th
    // percentile of (value - center), on a known triangle wave.
    let mut rig = Rig::new();
    // A linear sweep over [-0.5, 0.7] repeated: uniform distribution.
    let (step, running) = rig.run(JobKind::LookAround, |t| {
        let phase = (t / 2.0).fract() as f32;

        -0.5 + 1.2 * phase
    });
    let calib = done(step);
    let x = &calib.sides["left"].axes["x"];

    assert!((x.center - 0.1).abs() < 0.02, "center {}", x.center);
    // Uniform over 1.2 wide: p2 = -0.576 around the median, p98 = +0.576.
    assert!((x.range[0] + 0.576).abs() < 0.03, "lo {}", x.range[0]);
    assert!((x.range[1] - 0.576).abs() < 0.03, "hi {}", x.range[1]);

    match &running[0] {
        JobStep::Running(status) => {
            assert_eq!(status.kind, JobKind::LookAround);
            assert_eq!(status.phase, JobPhase::Recording);
            assert!(status.remaining_ms > 9000);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn look_around_enforces_the_signed_rule() {
    // Property: even a one-sided gaze leaves lo < 0 < hi after the job.
    let mut rig = Rig::new();
    // 80 % of the time at 0.0, 20 % at 0.4: median 0, p2 = 0, p98 = 0.4.
    let (step, _) = rig.run(JobKind::LookAround, |t| {
        if (t * 5.0).fract() < 0.2 { 0.4 } else { 0.0 }
    });
    let calib = done(step);
    let x = &calib.sides["left"].axes["x"];

    assert!(x.range[0] < 0.0 && x.range[1] > 0.0, "{:?}", x.range);
}

#[test]
fn look_around_fails_without_movement() {
    // Property: a nearly still signal fails with a "not enough movement" message.
    let mut rig = Rig::new();
    let (step, _) = rig.run(JobKind::LookAround, |t| 0.2 + 0.01 * (t as f32).sin());

    match step {
        JobStep::Failed { message } => {
            assert!(message.contains("not enough movement"), "{message}")
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn jobs_need_a_centerable_axis() {
    // Property: starting a recenter on an item without a center is an error.
    let layout = Layout::embedded();
    let item = layout.item("eyelid").expect("eyelid");
    let result = Job::start(
        JobKind::Recenter,
        item,
        &ItemCalib::default(),
        &Calibration::default().global,
        0.0,
    );

    assert!(matches!(result, Err(JobError::NoCenterableAxis(_))));
}

#[test]
fn job_step_json_shape() {
    // Property: steps serialise with a "state" tag and camelCase fields, and the
    // new phases use their camelCase names.
    let status = calib::JobStatus {
        kind: JobKind::LookAround,
        item: "gaze".to_owned(),
        phase: JobPhase::Recording,
        remaining_ms: 1500,
        phase_remaining_ms: 900,
        vr: false,
        stage: None,
    };

    assert_eq!(
        serde_json::to_value(JobStep::Running(status)).expect("json"),
        serde_json::json!({"state":"running","kind":"lookAround","item":"gaze","phase":"recording","remainingMs":1500,"phaseRemainingMs":900,"vr":false})
    );
    assert_eq!(
        serde_json::to_value(JobStep::Failed {
            message: "x".to_owned()
        })
        .expect("json"),
        serde_json::json!({"state":"failed","message":"x"})
    );
    assert_eq!(
        serde_json::to_value([JobPhase::KeepOpen, JobPhase::CloseEyes, JobPhase::OpenWide])
            .expect("json"),
        serde_json::json!(["keepOpen", "closeEyes", "openWide"])
    );
    assert_eq!(
        serde_json::to_value([JobKind::Eyelid, JobKind::Expression]).expect("json"),
        serde_json::json!(["eyelid", "expression"])
    );
}

/// The gaze axes of the left eye only, as with the right camera missing.
fn left_eye_only() -> BTreeSet<AxisKey> {
    ["x", "y"]
        .map(|axis| AxisKey::new("gaze", "left", axis))
        .into_iter()
        .collect()
}

#[test]
fn a_job_leaves_an_inactive_side_alone() {
    // Property: with one camera missing the job still calibrates the other eye,
    // and the missing eye keeps its calibration instead of learning a frozen value.
    let mut rig = Rig::new();

    rig.engine.set_active(Some(&left_eye_only()));

    let (step, _) = rig.run(JobKind::Recenter, |_| 0.13);
    let calib = done(step);

    assert!((calib.sides["left"].axes["x"].center - 0.13).abs() < 1e-6);
    assert_eq!(calib.sides["right"].axes["x"].center, 0.0);
}

#[test]
fn a_job_with_nothing_active_fails() {
    // Property: no data at all is reported, and doesn't count as a success that
    // changed nothing.
    let mut rig = Rig::new();

    rig.engine.set_active(Some(&BTreeSet::new()));

    for kind in [JobKind::Recenter, JobKind::LookAround] {
        let (step, _) = rig.run(kind, |_| 0.13);

        assert!(matches!(step, JobStep::Failed { .. }), "{step:?}");
    }
}

#[test]
fn eyelid_takes_the_median_of_each_window() {
    // Property: the open window gives the top of the range and the closed window
    // the bottom, both as medians, with center 0. Values during the settle
    // seconds of each window don't count, and neither does the end of the closed
    // window, where a closed eye settles lower than a blink reads.
    let mut rig = Rig::new();
    let (step, _) = rig.run_item("eyelid", JobKind::Eyelid, |t| match t {
        t if t < 10.0 => 0.9,
        t if t < 11.5 => 0.05,
        t if t < 15.0 => 0.3,
        t if t < 16.5 => 0.6,
        t if t < 18.5 => 0.1,
        _ => 0.02,
    });
    let calib = done(step);

    for side in ["left", "right"] {
        let lid = &calib.sides[side].axes["openness"];

        assert_eq!(lid.center, 0.0);
        assert!((lid.range[0] - 0.1).abs() < 1e-6, "{:?}", lid.range);
        assert!((lid.range[1] - 0.3).abs() < 1e-6, "{:?}", lid.range);
    }
}

/// An eyelid run: open 0.5 and closed 0.1, then `wide` in the wide window, with the
/// settle seconds of each window at values that must not count.
fn eyelid_signal(wide: f32) -> impl Fn(f64) -> f32 {
    move |t| match t {
        t if t < 10.0 => 0.9,
        t if t < 11.5 => 0.2,
        t if t < 15.0 => 0.5,
        t if t < 16.5 => 0.3,
        t if t < 20.0 => 0.1,
        t if t < 21.5 => 0.9,
        _ => wide,
    }
}

#[test]
fn eyelid_measures_the_wide_level() {
    // Property: the wide window's median becomes the side's wide level, its settle
    // seconds don't count, and nothing is noted.
    let mut rig = Rig::new();
    let (step, _) = rig.run_item("eyelid", JobKind::Eyelid, eyelid_signal(0.6));
    let result = done_result(step);

    for side in ["left", "right"] {
        let side = &result.calib.sides[side];

        assert!((side.axes["openness"].range[0] - 0.1).abs() < 1e-6);
        assert!((side.axes["openness"].range[1] - 0.5).abs() < 1e-6);
        assert!((side.wide.expect("wide") - 0.6).abs() < 1e-6);
        assert!((side.open_ceiling.expect("ceiling") - 0.5).abs() < 1e-6);
        assert!(
            !side.axes.contains_key("widen"),
            "a derived axis is not measured"
        );
    }
    assert!(result.notes.is_empty(), "{:?}", result.notes);
}

#[test]
fn eyelid_without_a_clear_wide_level_keeps_the_fallback() {
    // Property: a wide window barely above open (under 1.05 times it) or missing
    // still saves the range, clears an old wide level and notes it for each eye.
    for wide in [0.52_f32, f32::NAN] {
        let mut rig = Rig::new();
        for side in ["left", "right"] {
            rig.calibration
                .items
                .get_mut("eyelid")
                .expect("eyelid")
                .sides
                .get_mut(side)
                .expect("side")
                .wide = Some(0.7);
        }

        let (step, _) = rig.run_item("eyelid", JobKind::Eyelid, eyelid_signal(wide));
        let result = done_result(step);

        for side in ["left", "right"] {
            let side = &result.calib.sides[side];

            assert!((side.axes["openness"].range[1] - 0.5).abs() < 1e-6);
            assert_eq!(side.wide, None);
        }
        assert_eq!(result.notes.len(), 2, "{:?}", result.notes);
        assert!(result.notes[0].contains("open wide"), "{:?}", result.notes);
    }
}

#[test]
fn eyelid_reports_its_phases_in_order() {
    // Property: the job goes countdown, keep open, close eyes, open wide, and each phase
    // reports how long it has left, while the job reports its whole time.
    let mut rig = Rig::new();
    let (_, running) = rig.run_item("eyelid", JobKind::Eyelid, |_| 0.2);

    let statuses: Vec<_> = running
        .iter()
        .map(|step| match step {
            JobStep::Running(status) => status.clone(),
            other => panic!("{other:?}"),
        })
        .collect();

    let mut phases: Vec<JobPhase> = Vec::new();
    for status in &statuses {
        if phases.last() != Some(&status.phase) {
            phases.push(status.phase);
        }
    }
    assert_eq!(
        phases,
        [
            JobPhase::Countdown,
            JobPhase::KeepOpen,
            JobPhase::CloseEyes,
            JobPhase::OpenWide
        ]
    );

    // The first step of each phase shows that phase's full length.
    let first_of = |phase| {
        statuses
            .iter()
            .find(|status| status.phase == phase)
            .expect("phase")
    };
    assert_eq!(first_of(JobPhase::Countdown).phase_remaining_ms, 10000);
    assert_eq!(first_of(JobPhase::KeepOpen).phase_remaining_ms, 5000);
    assert_eq!(first_of(JobPhase::CloseEyes).phase_remaining_ms, 5000);
    assert_eq!(first_of(JobPhase::OpenWide).phase_remaining_ms, 5000);
    assert_eq!(statuses[0].remaining_ms, 25000);
    assert!(statuses.iter().all(|status| status.kind == JobKind::Eyelid));
}

#[test]
fn eyelid_fails_when_the_lid_does_not_drop() {
    // Property: a closed value not clearly below the open one fails, a reversed pair
    // fails too, so the axis can't turn around, and so does a closed value above 0.6
    // of open (the eye didn't really close in the window).
    for (open, closed) in [(0.3_f32, 0.29_f32), (0.1, 0.3), (0.5, 0.35)] {
        let mut rig = Rig::new();
        let (step, _) = rig.run_item("eyelid", JobKind::Eyelid, |t| {
            if t < 15.0 { open } else { closed }
        });
        let message = failure(step);

        assert!(message.contains("didn't seem to close"), "{message}");
    }
}

#[test]
fn eyelid_needs_samples_in_both_windows() {
    // Property: a closed window with no values fails with "not enough samples"
    // and changes nothing.
    let mut rig = Rig::new();
    let (step, _) = rig.run_item("eyelid", JobKind::Eyelid, |t| {
        if t < 16.5 { 0.3 } else { f32::NAN }
    });

    assert!(failure(step).contains("not enough samples"));
}

#[test]
fn eyelid_side_without_samples_keeps_its_calibration() {
    // Property: with the right eye's camera missing, the left lid is calibrated, the
    // right one keeps its own range, and inactive axes are not counted.
    let mut rig = Rig::new();
    let right_range = [0.2, 0.9];
    rig.calibration
        .items
        .get_mut("eyelid")
        .expect("eyelid")
        .sides
        .get_mut("right")
        .expect("right")
        .axes
        .get_mut("openness")
        .expect("openness")
        .range = right_range;

    let left_only = BTreeSet::from([AxisKey::new("eyelid", "left", "openness")]);
    rig.engine.set_active(Some(&left_only));

    let (step, _) = rig.run_item(
        "eyelid",
        JobKind::Eyelid,
        |t| {
            if t < 15.0 { 0.3 } else { 0.1 }
        },
    );
    let calib = done(step);

    let left = &calib.sides["left"].axes["openness"];
    assert!((left.range[0] - 0.1).abs() < 1e-6, "{:?}", left.range);
    assert!((left.range[1] - 0.3).abs() < 1e-6, "{:?}", left.range);
    assert_eq!(calib.sides["right"].axes["openness"].range, right_range);
}

#[test]
fn expression_takes_the_2nd_and_98th_percentiles() {
    // Property: a unit axis gets the 2nd and 98th percentile of the captured
    // values as its range, with center 0.
    let mut rig = Rig::new();
    // A ramp from 0.2 to 0.8 over the whole capture: uniform.
    let (step, _) = rig.run_item("mouth_funnel", JobKind::Expression, |t| {
        0.2 + 0.6 * (t / EXPRESSION_SEC) as f32
    });
    let calib = done(step);
    let amount = &calib.sides["center"].axes["amount"];

    assert_eq!(amount.center, 0.0);
    assert!((amount.range[0] - 0.212).abs() < 0.02, "{:?}", amount.range);
    assert!((amount.range[1] - 0.788).abs() < 0.02, "{:?}", amount.range);
}

#[test]
fn expression_is_one_recording_phase() {
    // Property: the expression capture is a single recording phase of the fixed
    // length, and its phase and job times agree.
    let mut rig = Rig::new();
    let (_, running) = rig.run_item("mouth_funnel", JobKind::Expression, |t| {
        0.2 + 0.6 * (t / EXPRESSION_SEC) as f32
    });

    match &running[0] {
        JobStep::Running(status) => {
            assert_eq!(status.kind, JobKind::Expression);
            assert_eq!(status.phase, JobPhase::Recording);
            assert_eq!(status.remaining_ms, 8000);
            assert_eq!(status.phase_remaining_ms, status.remaining_ms);
        }
        other => panic!("{other:?}"),
    }
    assert!(running.iter().all(|step| match step {
        JobStep::Running(status) => status.phase == JobPhase::Recording,
        other => panic!("{other:?}"),
    }));
}

#[test]
fn expression_fails_without_movement() {
    // Property: a nearly still face fails, because the range would be noise.
    let mut rig = Rig::new();
    let (step, _) = rig.run_item("mouth_funnel", JobKind::Expression, |t| {
        0.5 + 0.01 * (t as f32).sin()
    });

    assert!(failure(step).contains("not enough movement"));
}

#[test]
fn expression_on_a_signed_axis_is_symmetric_and_unsaturated() {
    // Property: a capture that moved only one way gets a symmetric range, so a
    // value halfway to the far end of that range maps to half, not to a saturated
    // value on the other side.
    let mut rig = Rig::new();
    let (step, _) = rig.run_item("jaw_x", JobKind::Expression, |t| {
        (0.6 * t / EXPRESSION_SEC) as f32
    });
    let calib = done(step);
    let x = &calib.sides["center"].axes["x"];

    assert!((x.range[0] + 0.6).abs() < 0.02, "{:?}", x.range);
    assert_eq!(x.range[0], -x.range[1]);

    let lo = x.range[0];
    assert!((x.map_simple(Domain::Signed, lo) + 1.0).abs() < 1e-5);
    assert!((x.map_simple(Domain::Signed, -0.3) + 0.5).abs() < 0.02);
}

#[test]
fn expression_on_a_signed_axis_keeps_its_center() {
    // Property: a signed expression measures around the existing center and keeps it.
    let mut rig = Rig::new();
    rig.calibration
        .items
        .get_mut("jaw_x")
        .expect("jaw_x")
        .sides
        .get_mut("center")
        .expect("center")
        .axes
        .get_mut("x")
        .expect("x")
        .center = 0.1;

    let (step, _) = rig.run_item("jaw_x", JobKind::Expression, |t| {
        0.1 + 0.6 * (t / EXPRESSION_SEC) as f32
    });
    let calib = done(step);
    let x = &calib.sides["center"].axes["x"];

    assert_eq!(x.center, 0.1);
    assert!((x.range[1] - 0.588).abs() < 0.02, "{:?}", x.range);
}

/// Sets the center of both brow sides.
fn set_brow_center(rig: &mut Rig, center: f32) {
    for side in ["left", "right"] {
        rig.calibration
            .items
            .get_mut("brow")
            .expect("brow")
            .sides
            .get_mut(side)
            .expect(side)
            .axes
            .get_mut("level")
            .expect("level")
            .center = center;
    }
}

#[test]
fn brow_recenter_measures_the_rest() {
    // Property: the brow is centerable, so a recenter takes its rest as the center.
    let mut rig = Rig::new();
    let (step, _) = rig.run_item("brow", JobKind::Recenter, |_| 0.2);
    let calib = done(step);

    for side in ["left", "right"] {
        assert!((calib.sides[side].axes["level"].center - 0.2).abs() < 1e-5);
    }
}

#[test]
fn brow_expression_fits_each_side_from_the_rest() {
    // Property: a centerable signed axis fits raised and lowered on their own,
    // so raising further than lowering still lets a full lowering reach -1.
    let mut rig = Rig::new();
    set_brow_center(&mut rig, 0.1);

    // From 0.4 below the rest to 0.8 above it, uniformly.
    let (step, _) = rig.run_item("brow", JobKind::Expression, |t| {
        0.1 - 0.4 + 1.2 * (t / EXPRESSION_SEC) as f32
    });
    let calib = done(step);
    let level = &calib.sides["left"].axes["level"];

    assert_eq!(level.center, 0.1);
    assert!((level.range[0] + 0.376).abs() < 0.02, "{:?}", level.range);
    assert!((level.range[1] - 0.776).abs() < 0.02, "{:?}", level.range);

    let lowest = level.range[0];
    assert!((level.map_simple(Domain::Signed, lowest) + 1.0).abs() < 1e-5);
    assert_eq!(
        level.map_simple(Domain::Signed, 0.0),
        0.0,
        "rest stays at 0"
    );
}

#[test]
fn brow_expression_keeps_the_side_it_did_not_move() {
    // Property: a capture that only lowered fits the lowered side and leaves the
    // raised end as it was, instead of saturating it.
    let mut rig = Rig::new();
    set_brow_center(&mut rig, 0.1);

    let (step, _) = rig.run_item("brow", JobKind::Expression, |t| {
        0.1 - 0.5 * (t / EXPRESSION_SEC) as f32
    });
    let calib = done(step);
    let level = &calib.sides["left"].axes["level"];

    assert!((level.range[0] + 0.49).abs() < 0.02, "{:?}", level.range);
    assert_eq!(level.range[1], 1.0);
}

#[test]
fn eyelid_needs_a_unit_axis_and_expression_does_not() {
    // Property: an eyelid job needs a unit axis, which gaze lacks, while an
    // expression job works on any axis.
    let layout = Layout::embedded();
    let gaze = layout.item("gaze").expect("gaze");
    let global = Calibration::default().global;

    let eyelid = Job::start(JobKind::Eyelid, gaze, &ItemCalib::default(), &global, 0.0);
    assert!(matches!(eyelid, Err(JobError::NoUnitAxis(ref id)) if id == "gaze"));

    let expression = Job::start(
        JobKind::Expression,
        gaze,
        &ItemCalib::default(),
        &global,
        0.0,
    );
    assert!(expression.is_ok());
}

/// Every action the default layout offers starts a job, on its own item.
#[test]
fn every_default_action_starts_a_job() {
    // Property: each item offers at least one action, and each action starts its job.
    let layout = Layout::embedded();
    let global = Calibration::default().global;

    for item in layout.items() {
        assert!(!item.actions.is_empty(), "{} offers nothing", item.id);

        for action in &item.actions {
            let kind = kind_of(action);

            if let Err(error) = Job::start(kind, item, &ItemCalib::default(), &global, 0.0) {
                panic!("{} {action:?}: {error}", item.id);
            }
        }
    }
}

/// The job an action of the default layout starts.
fn kind_of(action: &Action) -> JobKind {
    match action {
        Action::Recenter => JobKind::Recenter,
        Action::AutoCalibrate { method } => match method {
            AutoMethod::LookAround => JobKind::LookAround,
            AutoMethod::Eyelid => JobKind::Eyelid,
            AutoMethod::Expression => JobKind::Expression,
        },
    }
}

#[test]
fn default_layout_actions_are_the_expected_ones() {
    // Property: gaze keeps recenter and look-around, eyelid keeps its eyelid
    // action, brow measures its rest before its expression, and every other item
    // gets only the expression action.
    let layout = Layout::embedded();
    let actions_of = |id: &str| -> Vec<Action> { layout.item(id).expect("item").actions.clone() };

    assert_eq!(
        actions_of("gaze"),
        [
            Action::Recenter,
            Action::AutoCalibrate {
                method: AutoMethod::LookAround
            }
        ]
    );
    assert_eq!(
        actions_of("eyelid"),
        [Action::AutoCalibrate {
            method: AutoMethod::Eyelid
        }]
    );

    assert_eq!(
        actions_of("brow"),
        [
            Action::Recenter,
            Action::AutoCalibrate {
                method: AutoMethod::Expression
            }
        ]
    );

    let expression = [Action::AutoCalibrate {
        method: AutoMethod::Expression,
    }];
    for item in layout
        .items()
        .filter(|item| !["gaze", "eyelid", "brow"].contains(&item.id.as_str()))
    {
        assert_eq!(item.actions, expression, "{}", item.id);
    }
}

#[test]
fn a_result_replaces_only_what_the_job_measured() {
    // Property: merging a look-around into an item that was edited meanwhile takes the
    // center and range from the job, and the filter, clamp, curve, mode and sync from
    // the edits. Merging into the unchanged item gives the job's result itself.
    let mut rig = Rig::new();
    let item = rig.layout.item("gaze").expect("item").clone();
    let base = rig.calibration.items["gaze"].clone();
    let job = Job::start(
        JobKind::LookAround,
        &item,
        &base,
        &rig.calibration.global,
        0.0,
    )
    .expect("start");
    let (step, _) = rig.run(JobKind::LookAround, |t| 0.1 + 0.5 * (t as f32).sin());
    let result = done(step);

    assert_eq!(job.merge_into(base.clone(), &result), result);

    let mut edited = base;
    edited.lr_sync = 0.4;
    let side = edited.sides.get_mut("left").expect("side");
    side.mode = calib::MapMode::Graph;
    let x = side.axes.get_mut("x").expect("axis");
    x.clamp = [-0.5, 0.5];
    x.range = [-0.2, 0.2];
    x.curve = vec![calib::Point::new(-1.0, -0.7), calib::Point::new(1.0, 0.7)];
    x.filter.mode = FilterMode::None;
    let kept = x.clone();

    let merged = job.merge_into(edited, &result);

    let measured = &result.sides["left"].axes["x"];
    assert_eq!(
        merged.sides["left"].axes["x"],
        calib::AxisParams {
            center: measured.center,
            range: measured.range,
            ..kept
        }
    );
    assert_eq!(merged.sides["left"].mode, calib::MapMode::Graph);
    assert_eq!(merged.lr_sync, 0.4);
    assert_eq!(merged.sides["right"], result.sides["right"]);
}

#[test]
fn a_new_dot_fit_brings_its_whole_map() {
    // Property: a result with a new gaze fit replaces the mode, center, range and
    // curve together, also where the job wrote the value that was there before, since
    // the fit is wrong with anything else. The filter stays with the edit.
    let rig = Rig::new();
    let item = rig.layout.item("gaze").expect("item").clone();
    let base = rig.calibration.items["gaze"].clone();
    let job = Job::start(
        JobKind::LookAround,
        &item,
        &base,
        &rig.calibration.global,
        0.0,
    )
    .expect("start");

    let mut result = base.clone();
    let side = result.sides.get_mut("left").expect("side");
    side.mode = calib::MapMode::Graph;
    side.gaze_fit = Some(calib::GazeFit::default());

    let mut edited = base;
    let x = edited
        .sides
        .get_mut("left")
        .and_then(|side| side.axes.get_mut("x"))
        .expect("axis");
    x.center = 0.3;
    x.range = [-0.2, 0.2];
    x.curve = vec![calib::Point::new(-1.0, -0.7), calib::Point::new(1.0, 0.7)];
    x.filter.mode = FilterMode::None;

    let merged = job.merge_into(edited, &result);

    let mut expected = result;
    expected
        .sides
        .get_mut("left")
        .and_then(|side| side.axes.get_mut("x"))
        .expect("axis")
        .filter
        .mode = FilterMode::None;
    assert_eq!(merged, expected);
}
