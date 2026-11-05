//! Recenter and look-around jobs.

use std::collections::BTreeSet;

use calib::{
    AxisKey, Calibration, Engine, FilterMode, FilterSettings, FilterTuning, ItemCalib, Job,
    JobKind, JobPhase, JobStep, Layout, RawFrame,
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

    /// Runs a job to its end, feeding `signal(t)` to every gaze axis.
    fn run(&mut self, kind: JobKind, signal: impl Fn(f64) -> f32) -> (JobStep, Vec<JobStep>) {
        let item = self.layout.item("gaze").expect("gaze").clone();
        let base = self.calibration.items["gaze"].clone();
        let mut job = Job::start(kind, &item, &base, &self.calibration.global, 0.0).expect("start");
        let mut steps = Vec::new();

        for k in 0..2000 {
            let t = f64::from(k) / RATE;
            let mut frame = RawFrame::new();

            frame.set("gaze", "left", "x", signal(t));
            frame.set("gaze", "left", "y", signal(t));
            frame.set("gaze", "right", "x", signal(t));
            frame.set("gaze", "right", "y", signal(t));
            self.engine.ingest(&frame, t);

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
    match step {
        JobStep::Done(result) => result.calib,
        other => panic!("expected Done, got {other:?}"),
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
    rig.engine.ingest(&frame, 100.0);
    let out = rig.engine.tick(100.0, &rig.calibration);
    let centered = out
        .get(&calib::AxisKey::new("gaze", "left", "x"))
        .expect("o")
        .centered;

    assert!(centered.abs() < 1e-6);
}

#[test]
fn recenter_averages_the_final_window_and_reports_progress() {
    // Property: only the last 0.25 s count, the countdown phase precedes the
    // recording phase, and the remaining time shrinks to the delay.
    let mut rig = Rig::new();
    let (step, running) = rig.run(JobKind::Recenter, |t| if t < 1.5 { 0.9 } else { 0.1 });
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
    assert!(last.remaining_ms <= 250);
    assert!(
        running
            .windows(2)
            .all(|w| status(&w[1]).remaining_ms <= status(&w[0]).remaining_ms)
    );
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
    // Property: starting a job on an item without a center is an error.
    let layout = Layout::embedded();
    let item = layout.item("eyelid").expect("eyelid");
    let result = Job::start(
        JobKind::Recenter,
        item,
        &ItemCalib::default(),
        &Calibration::default().global,
        0.0,
    );

    assert!(result.is_err());
}

#[test]
fn job_step_json_shape() {
    // Property: steps serialise with a "state" tag and camelCase fields.
    let status = calib::JobStatus {
        kind: JobKind::LookAround,
        item: "gaze".to_owned(),
        phase: JobPhase::Recording,
        remaining_ms: 1500,
    };

    assert_eq!(
        serde_json::to_value(JobStep::Running(status)).expect("json"),
        serde_json::json!({"state":"running","kind":"lookAround","item":"gaze","phase":"recording","remainingMs":1500})
    );
    assert_eq!(
        serde_json::to_value(JobStep::Failed {
            message: "x".to_owned()
        })
        .expect("json"),
        serde_json::json!({"state":"failed","message":"x"})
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
