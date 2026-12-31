//! Timed calibration jobs (recenter, look around, eyelid, expression, VR gaze
//! dots) driven by engine outputs.

use serde::{Deserialize, Serialize};

use crate::engine::{AxisKey, EYE_SIDES, EYELID_ITEM, GAZE_ITEM, Outputs};
use crate::gaze_fit::{self, CheckDot, DotSample, EyeFit, GazeCheck};
use crate::gaze_run::{DotRecord, EyeRun, GazeRun, RunContext};
use crate::layout::{Axis, Domain, Item};
use crate::lid;
use crate::params::{AxisParams, Global, ItemCalib, MapMode, SideCalib};

/// Window at the end of a recenter's countdown whose median becomes the center. A
/// second rides out the model's noise, which a quarter second didn't.
pub const RECENTER_SAMPLE_WINDOW_SEC: f64 = 1.0;

/// Fewest of the precise recenter's dots an eye needs to be recentered.
pub const MIN_PRECISE_RECENTER_DOTS: usize = 3;

/// Smallest spread (p98 - p2) a look-around must show to be trusted.
pub const MIN_LOOK_AROUND_SPAN: f32 = 0.05;

/// Fewest samples a look-around needs to produce statistics.
pub const MIN_LOOK_AROUND_SAMPLES: usize = 10;

/// Length of an expression capture. Shorter than a look-around, since the user
/// can't hold a face expression for the 20 s look-around default.
pub const EXPRESSION_SEC: f64 = 8.0;

/// Smallest movement an expression must show to be trusted.
pub const MIN_EXPRESSION_SPAN: f32 = 0.05;

/// A step can't be confirmed sooner than this after its instructions appear, so a
/// double press doesn't skip the next ones unread.
pub const MIN_READ_SEC: f64 = 0.5;

/// Length of the eyelid job's open window, settle time included.
pub const EYELID_OPEN_SEC: f64 = 5.0;

/// Length of the eyelid job's closed window, settle time included.
pub const EYELID_CLOSED_SEC: f64 = 5.0;

/// Length of the eyelid job's wide window, settle time included.
pub const EYELID_WIDE_SEC: f64 = 5.0;

/// Start of each eyelid window that is skipped: the user has just confirmed the step,
/// and the lid still moves.
pub const EYELID_SETTLE_SEC: f64 = 1.5;

/// How much of the closed window, after the settle, gives the closed level. A closed
/// eye reads higher at first and settles lower over seconds (LEAP: about 0.20, then
/// 0.09); a blink looks like the first part, so that is the level that reads closed.
pub const EYELID_CLOSED_MEASURE_SEC: f64 = 2.0;

/// The closed level must be at most this share of the open level. A higher one means
/// the eye didn't really close in the window (LEAP measured about 0.4; a missed
/// closure gave 0.76).
pub const MAX_CLOSED_SHARE: f32 = 0.6;

/// Percentile of the open window that gives the relaxed ceiling (`open_ceiling`): how
/// high a relaxed open eye reads, short of the rare outlier.
pub const OPEN_CEILING_PERCENTILE: f32 = 0.95;

/// Smallest wide level, as a multiple of the open level, that counts as measured.
/// A smaller one is noise, and the widen keeps its fallback (the engine treats a
/// stored one the same way).
pub const MIN_WIDE_RATIO: f32 = crate::params::MIN_WIDE_RATIO;

/// The eyelid job's steps, with the length of each.
const EYELID_STEPS: [(JobPhase, f64); 3] = [
    (JobPhase::KeepOpen, EYELID_OPEN_SEC),
    (JobPhase::CloseEyes, EYELID_CLOSED_SEC),
    (JobPhase::OpenWide, EYELID_WIDE_SEC),
];

/// Fewest samples each eyelid window needs.
pub const MIN_EYELID_SAMPLES: usize = 5;

/// Smallest drop from open to closed an eyelid must show. Raw LEAP lids only
/// span about 0 to 0.4, so this rejects a lid that never really closed.
pub const MIN_EYELID_SPAN: f32 = 0.03;

/// Fewest check dots an eye needs for a check.
pub const MIN_CHECK_DOTS: usize = 3;

/// Fewest samples a dot needs, after the blinks and outliers are out.
pub const MIN_DOT_SAMPLES: usize = 5;

/// A dot sample whose raw lid is below this share of the eye's median raw lid
/// was taken during a blink, and is dropped.
const DOT_BLINK_SHARE: f32 = 0.6;

/// How many interquartile ranges outside the quartiles a dot sample may lie.
const DOT_IQR_REACH: f32 = 1.5;

/// Lower percentile of the look-around and expression ranges.
const RANGE_LOW_PERCENTILE: f32 = 0.02;

/// Upper percentile of the look-around and expression ranges.
const RANGE_HIGH_PERCENTILE: f32 = 0.98;

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    /// Moves the center to where the user looks.
    Recenter,

    /// Moves the gaze's center by its mean miss over a few dots shown in a VR
    /// headset, through the calibration as it is. Changes nothing but the center.
    PreciseRecenter,

    /// Measures center and range while the user looks around.
    LookAround,

    /// Measures the lid range while the user keeps the eyes open, closes them and opens
    /// them wide, each step once the user confirms it.
    Eyelid,

    /// Measures the range of an expression the user makes a few times.
    Expression,

    /// Fits the gaze to dots shown at known angles in a VR headset.
    GazeDots,

    /// Measures how far the gaze lands from dots shown in a VR headset, through the
    /// whole calibration. Changes nothing but the stored check.
    GazeCheck,

    /// The gaze's automatic calibration in a VR headset: a sequence of the jobs
    /// above (recenter, look-around, dots, check), each once the user confirms it,
    /// applied together at the end.
    GazeAuto,
}

/// Where a job of several steps is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStage {
    /// What the current step does.
    pub kind: JobKind,

    /// The current step, counted from 0, and how many there are.
    pub index: u32,
    pub count: u32,
}

/// Which part of the job is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobPhase {
    /// Waiting; the user gets ready.
    Countdown,

    /// Samples are being taken for the result.
    Recording,

    /// The eyes stay open.
    KeepOpen,

    /// The eyes close and stay closed.
    CloseEyes,

    /// The eyes open as wide as they can and stay so.
    OpenWide,
}

/// Progress of a running job, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobStatus {
    /// What the job does.
    pub kind: JobKind,

    /// The item being calibrated.
    pub item: String,

    /// Current phase.
    pub phase: JobPhase,

    /// Time until the job ends, in milliseconds.
    pub remaining_ms: u32,

    /// Time until the current phase ends, in milliseconds.
    pub phase_remaining_ms: u32,

    /// Whether the job guides the user in a VR headset.
    #[serde(default)]
    pub vr: bool,

    /// Whether the step in `stage` (and `phase`) hasn't begun: the user reads what it
    /// asks for, and it begins with [`Job::confirm`]. The times left stand still.
    #[serde(default)]
    pub waiting: bool,

    /// A job of several steps only (the eyelids, a sequence): its current step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<JobStage>,
}

/// The outcome of a finished job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobResult {
    /// What the job did.
    pub kind: JobKind,

    /// The item that was calibrated.
    pub item: String,

    /// The item's new calibration; the caller keeps the old one for undo.
    pub calib: ItemCalib,

    /// What went less than well without failing the job, in plain English.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,

    /// A dots or check job, or a sequence with one: what each dot measured, for
    /// the caller to keep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gaze_run: Option<GazeRun>,
}

/// What [`Job::advance`] reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum JobStep {
    /// Still going.
    Running(JobStatus),

    /// Finished with a result.
    Done(JobResult),

    /// Gave up.
    #[serde(rename_all = "camelCase")]
    Failed {
        /// Why, in plain English.
        message: String,
    },
}

/// Why a job could not start.
#[derive(Debug, thiserror::Error)]
pub enum JobError {
    /// The item has no axis with a center to calibrate.
    #[error("item {0:?} has no centerable axis")]
    NoCenterableAxis(String),

    /// The item has no axis in the unit range to measure the eyelid on.
    #[error("item {0:?} has no unit axis")]
    NoUnitAxis(String),

    /// The dots job needs the gaze item and at least one dot.
    #[error("the dot calibration needs the gaze item and at least one dot")]
    NoDots,

    /// A sequence needs steps on one item.
    #[error("a calibration sequence needs steps on one item")]
    BadSequence,
}

/// When one dot of a [`JobKind::GazeDots`] job is captured and where each eye
/// has to look, in output units (degrees over the gaze full scale, +x right, +y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DotWindow {
    pub from: f64,
    pub to: f64,

    /// Per eye, in the order left, right.
    pub targets: [[f32; 2]; 2],
}

/// One tick of a dots job for one eye: the raw gaze and, when the lid is live,
/// the raw lid.
#[derive(Debug, Clone, Copy)]
struct DotTick {
    window: usize,
    gaze: [f32; 2],
    lid: Option<f32>,
}

/// Where a job of several steps is, for whoever shows them ([`Job::step`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepAt {
    /// The current step, counted from 0.
    pub index: usize,

    /// When it began, or `None` while it waits to be confirmed.
    pub started: Option<f64>,
}

/// Whether the current step of a job of several steps runs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Gate {
    /// The user reads what the step asks for, since this time.
    Waiting(f64),

    /// The step runs since this time, when the user confirmed it.
    Open(f64),
}

/// Samples collected for one (side, axis).
struct Target {
    side: String,
    axis: String,
    domain: Domain,
    centerable: bool,

    /// Raw values with the time they were taken. The fits use medians and
    /// percentiles, which the noise doesn't move much.
    samples: Vec<(f64, f32)>,
}

/// A running calibration job.
pub struct Job {
    kind: JobKind,
    item: String,
    started: f64,
    duration: f64,
    base: ItemCalib,
    targets: Vec<Target>,

    /// A gaze look-around only: per eye, (raw lid, raw gaze x and y) of each tick,
    /// for learning how the lid's open level follows the gaze.
    lid_samples: [Vec<(f32, [f32; 2])>; 2],

    /// A dots job only: its windows, and per eye the ticks inside them.
    dots: Vec<DotWindow>,
    dot_ticks: [Vec<DotTick>; 2],

    /// A dots job only: degrees per output unit, for the report.
    full_scale_deg: f32,

    /// A dots job only: (raw lid, raw gaze) of an earlier look-around, learned from
    /// together with the dots' own when the lid model is fitted.
    extra_lid_samples: [Vec<(f32, [f32; 2])>; 2],

    /// A gaze recenter only: where each eye looks, in output units, when the user
    /// looks at a dot straight ahead. An eye sits off the head's middle, so in VR it
    /// turns a little toward a dot in front. Without it both look at 0.
    straight_ahead: Option<[[f32; 2]; 2]>,

    /// What the caller knew at the start, put on the run record this job ends with.
    run_context: RunContext,

    /// A sequence only: the run records of the steps done so far, merged.
    gaze_run: Option<GazeRun>,

    /// Shown in the status, so the UI can point the user at the headset.
    vr: bool,

    /// A sequence only: its steps, each moved to the time the user confirms it.
    stages: Vec<Job>,

    /// A job of several steps only (the eyelids, a sequence): the current step and
    /// whether it runs. `None` on a job that runs straight through.
    current: usize,
    gate: Option<Gate>,

    /// The eyelid job only: when each step confirmed so far began.
    eyelid_from: Vec<f64>,
}

impl Job {
    /// Starts a job on `item` at time `t`.
    ///
    /// `base` is the item's current calibration (the result keeps everything
    /// the job does not change) and `global` supplies the recenter and
    /// look-around durations. An eyelid job waits for [`Self::confirm`] before each
    /// of its steps, the first included.
    pub fn start(
        kind: JobKind,
        item: &Item,
        base: &ItemCalib,
        global: &Global,
        t: f64,
    ) -> Result<Self, JobError> {
        let (seconds, targets) = match kind {
            JobKind::Recenter => (
                f64::from(global.recenter_delay_sec),
                centerable_targets(item)?,
            ),
            JobKind::LookAround => (
                f64::from(global.auto_calibrate_sec),
                centerable_targets(item)?,
            ),
            JobKind::Eyelid => (
                EYELID_STEPS.iter().map(|(_, seconds)| seconds).sum(),
                unit_targets(item)?,
            ),
            JobKind::Expression => (EXPRESSION_SEC, targets_where(item, |_| true)),
            JobKind::GazeDots | JobKind::GazeCheck | JobKind::PreciseRecenter => {
                return Err(JobError::NoDots);
            }
            JobKind::GazeAuto => return Err(JobError::BadSequence),
        };

        Ok(Self {
            kind,
            item: item.id.clone(),
            started: t,
            duration: seconds,
            base: base.clone(),
            targets,
            lid_samples: [Vec::new(), Vec::new()],
            dots: Vec::new(),
            dot_ticks: [Vec::new(), Vec::new()],
            full_scale_deg: 30.0,
            extra_lid_samples: [Vec::new(), Vec::new()],
            straight_ahead: None,
            run_context: RunContext::default(),
            gaze_run: None,
            vr: false,
            stages: Vec::new(),
            current: 0,
            gate: (kind == JobKind::Eyelid).then_some(Gate::Waiting(t)),
            eyelid_from: Vec::new(),
        })
    }

    /// Starts a recenter on `item` at time `t` that takes `seconds`, the last
    /// [`RECENTER_SAMPLE_WINDOW_SEC`] of them averaged. The VR recenters are quicker
    /// than the desktop countdown.
    pub fn start_recenter(
        item: &Item,
        base: &ItemCalib,
        seconds: f64,
        t: f64,
    ) -> Result<Self, JobError> {
        let global = Global {
            recenter_delay_sec: 1.0,
            ..Global::default()
        };
        let mut job = Self::start(JobKind::Recenter, item, base, &global, t)?;

        job.duration = seconds.max(RECENTER_SAMPLE_WINDOW_SEC);

        Ok(job)
    }

    /// Runs `steps` one after another as one job, started at time `t`. Before each step,
    /// the first included, it waits for [`Self::confirm`] and collects nothing; the step
    /// then moves to that moment, so the times it was built with only count from its own
    /// start. Each step starts from what the one before it found, and the result is
    /// applied only once the last one is done. The steps are marked as guided in VR when
    /// the sequence is.
    pub fn start_sequence(kind: JobKind, steps: Vec<Job>, t: f64) -> Result<Self, JobError> {
        let Some(first) = steps.first() else {
            return Err(JobError::BadSequence);
        };
        if steps.iter().any(|step| step.item != first.item) {
            return Err(JobError::BadSequence);
        }

        let (item, base) = (first.item.clone(), first.base.clone());
        let duration = steps.iter().map(|step| step.duration).sum();
        let vr = steps.iter().any(|step| step.vr);

        Ok(Self {
            kind,
            item,
            started: t,
            duration,
            base,
            targets: Vec::new(),
            lid_samples: [Vec::new(), Vec::new()],
            dots: Vec::new(),
            dot_ticks: [Vec::new(), Vec::new()],
            full_scale_deg: 30.0,
            extra_lid_samples: [Vec::new(), Vec::new()],
            straight_ahead: None,
            run_context: RunContext::default(),
            gaze_run: None,
            vr,
            stages: steps,
            current: 0,
            gate: Some(Gate::Waiting(t)),
            eyelid_from: Vec::new(),
        })
    }

    /// Starts a [`JobKind::GazeDots`] job on the gaze `item` at time `t`, which ends
    /// with the last of `dots`. `full_scale_deg` is the gaze full scale the targets
    /// were worked out with.
    pub fn start_dots(
        item: &Item,
        base: &ItemCalib,
        dots: Vec<DotWindow>,
        full_scale_deg: f32,
        t: f64,
    ) -> Result<Self, JobError> {
        Self::start_dot_job(JobKind::GazeDots, item, base, dots, full_scale_deg, t)
    }

    /// Starts a [`JobKind::GazeCheck`] job: like [`Self::start_dots`], but it measures
    /// the calibration instead of fitting one.
    pub fn start_check(
        item: &Item,
        base: &ItemCalib,
        dots: Vec<DotWindow>,
        full_scale_deg: f32,
        t: f64,
    ) -> Result<Self, JobError> {
        Self::start_dot_job(JobKind::GazeCheck, item, base, dots, full_scale_deg, t)
    }

    /// Starts a [`JobKind::PreciseRecenter`] job: like [`Self::start_dots`], but it
    /// only moves the gaze's center, by the mean miss over the dots.
    pub fn start_precise_recenter(
        item: &Item,
        base: &ItemCalib,
        dots: Vec<DotWindow>,
        full_scale_deg: f32,
        t: f64,
    ) -> Result<Self, JobError> {
        Self::start_dot_job(
            JobKind::PreciseRecenter,
            item,
            base,
            dots,
            full_scale_deg,
            t,
        )
    }

    fn start_dot_job(
        kind: JobKind,
        item: &Item,
        base: &ItemCalib,
        dots: Vec<DotWindow>,
        full_scale_deg: f32,
        t: f64,
    ) -> Result<Self, JobError> {
        let end = dots
            .iter()
            .map(|dot| dot.to)
            .fold(f64::NEG_INFINITY, f64::max);

        if item.id != GAZE_ITEM || dots.is_empty() || !end.is_finite() || end <= t {
            return Err(JobError::NoDots);
        }

        Ok(Self {
            kind,
            item: item.id.clone(),
            started: t,
            duration: end - t,
            base: base.clone(),
            targets: Vec::new(),
            lid_samples: [Vec::new(), Vec::new()],
            dots,
            dot_ticks: [Vec::new(), Vec::new()],
            full_scale_deg,
            extra_lid_samples: [Vec::new(), Vec::new()],
            straight_ahead: None,
            run_context: RunContext::default(),
            gaze_run: None,
            vr: true,
            stages: Vec::new(),
            current: 0,
            gate: None,
            eyelid_from: Vec::new(),
        })
    }

    /// Gives a gaze recenter where each eye looks straight ahead (left, right; x, y
    /// in output units over `full_scale_deg`), so the gaze reads that there rather
    /// than 0.
    ///
    /// On the gaze it also records each eye's raw gaze over the window the median
    /// reads, as one dot, for the run record.
    pub fn with_straight_ahead(mut self, targets: [[f32; 2]; 2], full_scale_deg: f32) -> Self {
        self.straight_ahead = Some(targets);
        self.full_scale_deg = full_scale_deg;

        if self.kind == JobKind::Recenter && self.item == GAZE_ITEM {
            self.dots = vec![DotWindow {
                from: self.end() - RECENTER_SAMPLE_WINDOW_SEC,
                // The window runs to the last tick, which lands on the end itself.
                to: f64::INFINITY,
                targets,
            }];
        }

        self
    }

    /// Puts what the caller knows at the start (time, model, eye positions) on the
    /// run record a dots or check job, or a sequence with one, ends with.
    pub fn with_run_context(mut self, context: RunContext) -> Self {
        self.run_context = context;
        self
    }

    /// Marks the job as guided in VR, which its status reports.
    pub fn in_vr(mut self) -> Self {
        self.vr = true;
        self
    }

    /// What the job does.
    pub fn kind(&self) -> JobKind {
        self.kind
    }

    /// Begins the step the job waits with, at time `t`: the user has read what it asks
    /// for. True when a step began; false when none waits, or its instructions have
    /// shown for less than [`MIN_READ_SEC`].
    pub fn confirm(&mut self, t: f64) -> bool {
        match self.gate {
            Some(Gate::Waiting(since)) if t >= since + MIN_READ_SEC => {}
            _ => return false,
        }

        match self.stages.get_mut(self.current) {
            Some(stage) => stage.move_to(t),
            None => self.eyelid_from.push(t),
        }
        self.gate = Some(Gate::Open(t));

        true
    }

    /// Where a job of several steps is; `None` for a job that runs straight through.
    pub fn step(&self) -> Option<StepAt> {
        self.gate.map(|gate| StepAt {
            index: self.current,
            started: match gate {
                Gate::Waiting(_) => None,
                Gate::Open(from) => Some(from),
            },
        })
    }

    /// Moves the job, with its dots, to start at time `t`.
    fn move_to(&mut self, t: f64) {
        let by = t - self.started;

        self.started = t;
        for dot in &mut self.dots {
            dot.from += by;
            dot.to += by;
        }
    }

    /// Takes this tick's samples (`outputs`) and reports the progress.
    ///
    /// Call it once per engine tick with the outputs of that tick. After it
    /// returned `Done` or `Failed` the job is spent.
    pub fn advance(&mut self, t: f64, outputs: &Outputs) -> JobStep {
        if !self.stages.is_empty() {
            return self.advance_sequence(t, outputs);
        }

        // Nothing is measured while the user reads what the next step asks for.
        if let Some(Gate::Waiting(_)) = self.gate {
            return JobStep::Running(self.eyelid_status(t));
        }

        // Collect first, so the final tick's sample counts.
        for (key, out) in outputs.item(&self.item) {
            // An inactive axis repeats an old value, which isn't a measurement.
            if !out.active {
                continue;
            }

            // A recenter moves the center under the gaze correction; everything
            // else here measures the axis as the source gives it.
            let value = match self.kind {
                JobKind::Recenter => self.recenter_value(key, out.raw, outputs),
                _ => out.raw,
            };

            let target = self
                .targets
                .iter_mut()
                .find(|target| target.side == key.side && target.axis == key.axis);

            if let Some(target) = target {
                target.samples.push((t, value));
            }
        }

        if self.kind == JobKind::LookAround && self.item == GAZE_ITEM {
            self.collect_lid_samples(outputs);
        }

        // A recenter has a dot only on the gaze in VR (`with_straight_ahead`).
        if matches!(
            self.kind,
            JobKind::GazeDots | JobKind::GazeCheck | JobKind::PreciseRecenter | JobKind::Recenter
        ) {
            self.collect_dot_ticks(t, outputs);
        }

        // Recenter only needs the newest window, so older samples go. This covers
        // every target, because one that went inactive must not keep old samples.
        if self.kind == JobKind::Recenter {
            for target in &mut self.targets {
                target
                    .samples
                    .retain(|&(ts, _)| ts >= t - RECENTER_SAMPLE_WINDOW_SEC);
            }
        }

        if self.kind == JobKind::Eyelid {
            let (_, seconds) = EYELID_STEPS[self.current];

            if t < self.eyelid_from[self.current] + seconds {
                return JobStep::Running(self.eyelid_status(t));
            }
            if self.current + 1 < EYELID_STEPS.len() {
                self.current += 1;
                self.gate = Some(Gate::Waiting(t));

                return JobStep::Running(self.eyelid_status(t));
            }

            return self.conclude();
        }

        let remaining = (self.end() - t).max(0.0);
        if remaining > 0.0 {
            let (phase, phase_end) = self.phase_at(t);

            return JobStep::Running(JobStatus {
                kind: self.kind,
                item: self.item.clone(),
                phase,
                remaining_ms: millis(remaining),
                phase_remaining_ms: millis((phase_end - t).max(0.0)),
                vr: self.vr,
                waiting: false,
                stage: None,
            });
        }

        self.conclude()
    }

    /// The status of the eyelid job at time `t`.
    fn eyelid_status(&self, t: f64) -> JobStatus {
        let (phase, seconds) = EYELID_STEPS[self.current];
        let later: f64 = EYELID_STEPS[self.current + 1..]
            .iter()
            .map(|(_, seconds)| seconds)
            .sum();

        // A step not begun yet has its whole time left.
        let left = match self.gate {
            Some(Gate::Open(from)) => (from + seconds - t).clamp(0.0, seconds),
            _ => seconds,
        };

        JobStatus {
            kind: self.kind,
            item: self.item.clone(),
            phase,
            remaining_ms: millis(left + later),
            phase_remaining_ms: millis(left),
            vr: self.vr,
            waiting: matches!(self.gate, Some(Gate::Waiting(_))),
            stage: Some(JobStage {
                kind: self.kind,
                index: self.current as u32,
                count: EYELID_STEPS.len() as u32,
            }),
        }
    }

    /// Works the result out once everything is collected.
    fn conclude(&self) -> JobStep {
        match self.finish() {
            Ok((calib, notes, gaze_run)) => JobStep::Done(JobResult {
                kind: self.kind,
                item: self.item.clone(),
                calib,
                notes,
                gaze_run: gaze_run.map(|run| self.with_context(run)),
            }),
            Err(message) => JobStep::Failed { message },
        }
    }

    /// `current` with what this job changed in `result`.
    ///
    /// The item can be edited while the job runs, and the result holds the values
    /// from before those edits. So only what the job changed against its base goes
    /// into `current`. Where an edit and the job changed the same value, the job
    /// wins, since the user asked it to measure that value.
    pub fn merge_into(&self, mut current: ItemCalib, result: &ItemCalib) -> ItemCalib {
        let empty = SideCalib::default();

        for (id, done) in &result.sides {
            let before = self.base.sides.get(id).unwrap_or(&empty);
            if done == before {
                continue;
            }

            let side = current.sides.entry(id.clone()).or_default();

            // A fit and the map mode go together, whether the fit is new or dropped.
            let fit_changed = done.gaze_fit != before.gaze_fit;
            if fit_changed || done.mode != before.mode {
                side.gaze_fit = done.gaze_fit;
                side.mode = done.mode;
            }

            if done.gaze_check != before.gaze_check {
                side.gaze_check = done.gaze_check.clone();
            }
            if done.lid_by_gaze != before.lid_by_gaze {
                side.lid_by_gaze = done.lid_by_gaze;
            }
            if done.wide != before.wide {
                side.wide = done.wide;
            }
            if done.open_ceiling != before.open_ceiling {
                side.open_ceiling = done.open_ceiling;
            }

            // A new fit is only right with its own center, range and curves, also
            // where they happen to equal the old ones.
            let new_fit = fit_changed && done.gaze_fit.is_some();

            for (axis, done) in &done.axes {
                let Some(before) = before.axes.get(axis) else {
                    side.axes.insert(axis.clone(), done.clone());
                    continue;
                };
                let params = side
                    .axes
                    .entry(axis.clone())
                    .or_insert_with(|| before.clone());

                // A range counts from its center, so it brings the center along.
                let new_range = new_fit || done.range != before.range;
                if new_range {
                    params.range = done.range;
                }
                if new_range || done.center != before.center {
                    params.center = done.center;
                }
                if new_fit || done.curve != before.curve {
                    params.curve = done.curve.clone();
                    params.symmetric = done.symmetric;
                }
            }
        }

        current
    }

    /// A gaze axis' raw value through the gaze fit of the job's base, with the other
    /// axis of that eye from the same tick; any other axis' raw value. The fit is the
    /// base's rather than the engine's, so a recenter in a sequence works under the
    /// fit the steps before it found.
    fn recenter_value(&self, key: &AxisKey, raw: f32, outputs: &Outputs) -> f32 {
        let fit = (self.item == GAZE_ITEM)
            .then(|| self.base.sides.get(&key.side))
            .flatten()
            .and_then(|side| side.gaze_fit);
        let axis = ["x", "y"].iter().position(|&axis| axis == key.axis);

        let (Some(fit), Some(axis)) = (fit, axis) else {
            return raw;
        };
        let other = outputs
            .get(&AxisKey::new(GAZE_ITEM, &key.side, ["y", "x"][axis]))
            .filter(|out| out.active)
            .map(|out| out.raw);

        match other {
            Some(other) => {
                let pair = if axis == 0 {
                    [raw, other]
                } else {
                    [other, raw]
                };

                fit.apply(pair)[axis]
            }
            None => f32::NAN,
        }
    }

    /// Where a gaze recenter's target has to read: that eye's straight-ahead target
    /// on its axis, or 0. `None` on any other item.
    fn straight_ahead_of(&self, target: &Target) -> Option<f32> {
        if self.item != GAZE_ITEM {
            return None;
        }

        let eye = EYE_SIDES.iter().position(|side| *side == target.side)?;
        let axis = ["x", "y"].iter().position(|axis| *axis == target.axis)?;

        Some(
            self.straight_ahead
                .map_or(0.0, |targets| targets[eye][axis]),
        )
    }

    /// One tick of a sequence: the running step takes it, and a step that is done
    /// hands what it found to the next, which waits for the user.
    fn advance_sequence(&mut self, t: f64, outputs: &Outputs) -> JobStep {
        if let Some(Gate::Waiting(_)) = self.gate {
            return JobStep::Running(self.waiting_status());
        }

        let index = self.current;
        let count = self.stages.len();
        let later = self.duration_from(index + 1);
        let step = &mut self.stages[index];

        let result = match step.advance(t, outputs) {
            JobStep::Failed { message } => return JobStep::Failed { message },
            JobStep::Running(status) => {
                return JobStep::Running(JobStatus {
                    kind: self.kind,
                    remaining_ms: status.remaining_ms + millis(later),
                    vr: self.vr,
                    stage: Some(JobStage {
                        kind: step.kind,
                        index: index as u32,
                        count: count as u32,
                    }),
                    ..status
                });
            }
            JobStep::Done(result) => result,
        };

        let lid_samples = std::mem::take(&mut step.lid_samples);

        if let Some(run) = result.gaze_run {
            match &mut self.gaze_run {
                Some(earlier) => earlier.merge(run),
                None => self.gaze_run = Some(run),
            }
        }

        if index + 1 == count {
            let gaze_run = self.gaze_run.take().map(|run| self.with_context(run));

            return JobStep::Done(JobResult {
                kind: self.kind,
                item: self.item.clone(),
                calib: result.calib,
                notes: result.notes,
                gaze_run,
            });
        }

        self.current += 1;
        self.gate = Some(Gate::Waiting(t));

        let next = &mut self.stages[self.current];
        next.base = result.calib;
        if next.kind == JobKind::GazeDots {
            next.extra_lid_samples = lid_samples;
        }

        JobStep::Running(self.waiting_status())
    }

    /// The status of a sequence that waits with its current step.
    fn waiting_status(&self) -> JobStatus {
        let step = &self.stages[self.current];

        JobStatus {
            kind: self.kind,
            item: self.item.clone(),
            phase: JobPhase::Countdown,
            remaining_ms: millis(self.duration_from(self.current)),
            phase_remaining_ms: millis(step.duration),
            vr: self.vr,
            waiting: true,
            stage: Some(JobStage {
                kind: step.kind,
                index: self.current as u32,
                count: self.stages.len() as u32,
            }),
        }
    }

    /// How long a sequence's steps from `index` on take, the waits not counted.
    fn duration_from(&self, index: usize) -> f64 {
        self.stages[index..].iter().map(|step| step.duration).sum()
    }

    /// `run` with this job's context on it.
    fn with_context(&self, mut run: GazeRun) -> GazeRun {
        run.context = self.run_context.clone();
        run
    }

    /// When the job ends.
    fn end(&self) -> f64 {
        self.started + self.duration
    }

    /// The phase at time `t`, and the time that phase ends.
    fn phase_at(&self, t: f64) -> (JobPhase, f64) {
        match self.kind {
            JobKind::Recenter => {
                // The last moments of a recenter are the averaged ones.
                let recording_from = self.end() - RECENTER_SAMPLE_WINDOW_SEC;

                if t >= recording_from {
                    (JobPhase::Recording, self.end())
                } else {
                    (JobPhase::Countdown, recording_from)
                }
            }
            JobKind::LookAround | JobKind::Expression | JobKind::GazeAuto => {
                (JobPhase::Recording, self.end())
            }
            JobKind::GazeDots | JobKind::GazeCheck | JobKind::PreciseRecenter => {
                // Recording inside a capture window, waiting for the next one otherwise.
                match self.dots.iter().find(|dot| t < dot.to) {
                    Some(dot) if t >= dot.from => (JobPhase::Recording, dot.to),
                    Some(dot) => (JobPhase::Countdown, dot.from),
                    None => (JobPhase::Recording, self.end()),
                }
            }
            JobKind::Eyelid => unreachable!("reported by its own status"),
        }
    }

    /// Computes the new calibration from the collected samples.
    fn finish(&self) -> Result<(ItemCalib, Vec<String>, Option<GazeRun>), String> {
        if self.kind == JobKind::GazeDots {
            let (calib, run) = self.finish_dots()?;
            return Ok((calib, Vec::new(), Some(run)));
        }
        if self.kind == JobKind::GazeCheck {
            let (calib, run) = self.finish_check();
            return Ok((calib, Vec::new(), Some(run)));
        }
        if self.kind == JobKind::PreciseRecenter {
            let (calib, notes, run) = self.finish_precise_recenter()?;
            return Ok((calib, notes, Some(run)));
        }

        let mut calib = self.base.clone();
        let mut notes = Vec::new();

        // With one eye's camera missing, the other eye can still be calibrated.
        // The missing one keeps what it has.
        if self.targets.iter().all(|target| target.samples.is_empty()) {
            return Err("no samples received".to_owned());
        }

        for target in self
            .targets
            .iter()
            .filter(|target| !target.samples.is_empty())
        {
            // A NaN from a model says nothing about the axis, so it is dropped first.
            let timed: Vec<(f64, f32)> = target
                .samples
                .iter()
                .copied()
                .filter(|&(_, v)| v.is_finite())
                .collect();

            let side = calib.sides.entry(target.side.clone()).or_default();
            let mode = side.mode;
            let params = side
                .axes
                .entry(target.axis.clone())
                .or_insert_with(|| AxisParams::default_for(target.domain));

            match self.kind {
                JobKind::Recenter => {
                    if timed.is_empty() {
                        return Err("no samples received".to_owned());
                    }

                    // Centering on the median of the raw value makes the centered
                    // value zero, whatever the old center was. A median, because a
                    // blink or a glance in the window shouldn't pull it.
                    let mut values = values_of(&timed);
                    values.sort_by(f32::total_cmp);
                    let mean = percentile(&values, 0.5);

                    // The gaze must also read where the eye looks, through its map. A
                    // dot fit's curves don't pass through 0, so a center on the mean
                    // alone left the gaze off by what the curves give at 0.
                    params.center = match self.straight_ahead_of(target) {
                        Some(goal) => mean - params.centered_for(target.domain, mode, goal),
                        None => mean,
                    };
                }
                JobKind::LookAround => {
                    let mut values = values_of(&timed);
                    let (center, range) = look_around_fit(&mut values, target)?;

                    params.center = center;
                    params.range = range;
                }
                JobKind::GazeDots
                | JobKind::GazeCheck
                | JobKind::GazeAuto
                | JobKind::PreciseRecenter => {
                    unreachable!("finished by its own finish or the sequence")
                }
                JobKind::Expression => {
                    let mut values = values_of(&timed);
                    let range = expression_fit(&mut values, target, params.center, params.range)?;

                    // Unit axes have no center; the range alone places the values.
                    if target.domain == Domain::Unit {
                        params.center = 0.0;
                    }
                    params.range = range;
                }
                JobKind::Eyelid => {
                    let (range, wide, ceiling) = self.eyelid_fit(&timed, target)?;

                    params.center = 0.0;
                    params.range = range;

                    // A wide level from an older run belongs to the old range, so it
                    // goes even when this run didn't measure a new one.
                    side.wide = wide;
                    side.open_ceiling = Some(ceiling);
                    if wide.is_none() {
                        notes.push(format!(
                            "the {} eye didn't seem to open wide, so its widen uses the default level",
                            target.side
                        ));
                    }
                }
            }

            *params = std::mem::take(params).normalized_for(target.domain);
        }

        if self.kind == JobKind::LookAround && self.item == GAZE_ITEM {
            // A look-around measures the raw gaze, so a dot fit it replaces goes, and
            // the side goes back to the range map the look-around just set.
            for target in self
                .targets
                .iter()
                .filter(|target| !target.samples.is_empty())
            {
                if let Some(side) = calib.sides.get_mut(&target.side) {
                    side.gaze_check = None;

                    if side.gaze_fit.take().is_some() {
                        side.mode = MapMode::Simple;
                    }
                }
            }

            self.fit_lid_by_gaze(&mut calib);
        }

        let run = (self.kind == JobKind::Recenter && !self.dots.is_empty())
            .then(|| self.fast_recenter_run(&calib));

        Ok((calib, notes, run))
    }

    /// A one-dot recenter's run record: each eye that sent samples, with the dot
    /// and the center it left.
    fn fast_recenter_run(&self, calib: &ItemCalib) -> GazeRun {
        let mut run = self.empty_run();

        for (index, side) in EYE_SIDES.iter().enumerate() {
            if self.dot_ticks[index].is_empty() {
                continue;
            }

            run.eyes.push(EyeRun {
                fast_recenter: self.dot_records(index),
                ..eye_run(calib, side)
            });
        }

        run
    }

    /// Keeps each eye's raw gaze, and raw lid, while a dot is being captured.
    fn collect_dot_ticks(&mut self, t: f64, outputs: &Outputs) {
        let Some(window) = self.dots.iter().position(|dot| t >= dot.from && t < dot.to) else {
            return;
        };

        for (side, ticks) in EYE_SIDES.iter().zip(&mut self.dot_ticks) {
            let live = |item: &str, axis: &str| {
                outputs
                    .get(&AxisKey::new(item, side, axis))
                    .filter(|out| out.active && out.raw.is_finite())
                    .map(|out| out.raw)
            };

            if let (Some(x), Some(y)) = (live(GAZE_ITEM, "x"), live(GAZE_ITEM, "y")) {
                ticks.push(DotTick {
                    window,
                    gaze: [x, y],
                    lid: live(EYELID_ITEM, "openness"),
                });
            }
        }
    }

    /// Measures each eye's gaze through the base calibration at the dots. An eye
    /// with fewer than [`MIN_CHECK_DOTS`] usable dots gets no check. A check never
    /// fails: the calibration it measures is good or bad either way.
    fn finish_check(&self) -> (ItemCalib, GazeRun) {
        let mut calib = self.base.clone();
        let mut run = self.empty_run();

        for (index, side) in EYE_SIDES.iter().enumerate() {
            if self.dot_ticks[index].is_empty() {
                continue;
            }

            let records = self.dot_records(index);
            run.eyes.push(EyeRun {
                check: records.clone(),
                ..eye_run(&calib, side)
            });

            let Some(side_calib) = calib.sides.get_mut(*side) else {
                continue;
            };

            let dots: Vec<CheckDot> = records
                .iter()
                .filter_map(|record| {
                    record.raw.map(|raw| CheckDot {
                        target: record.target,
                        got: gaze_output(side_calib, raw),
                    })
                })
                .collect();

            if dots.len() < MIN_CHECK_DOTS {
                continue;
            }

            let mut misses: Vec<f32> = dots
                .iter()
                .map(|dot| {
                    (dot.got[0] - dot.target[0]).hypot(dot.got[1] - dot.target[1])
                        * self.full_scale_deg
                })
                .collect();
            misses.sort_by(f32::total_cmp);

            side_calib.gaze_check = Some(GazeCheck {
                median_deg: percentile(&misses, 0.5),
                max_deg: misses.last().copied().unwrap_or(0.0),
                dots,
            });
        }

        (calib, run)
    }

    /// Moves each eye's gaze center by the mean miss over the dots, through the
    /// base's fit and map, so that on average each dot reads where that eye looks.
    /// Only an offset: a gain or a tilt from a few dots would follow their noise, and
    /// what moves between runs is a shift. An eye with fewer than
    /// [`MIN_PRECISE_RECENTER_DOTS`] usable dots keeps its center, with a note; the
    /// job fails only when no eye could be recentered.
    fn finish_precise_recenter(&self) -> Result<(ItemCalib, Vec<String>, GazeRun), String> {
        let mut calib = self.base.clone();
        let mut run = self.empty_run();
        let mut notes = Vec::new();
        let mut moved = 0;

        for (index, side) in EYE_SIDES.iter().enumerate() {
            if self.dot_ticks[index].is_empty() {
                continue;
            }

            let records = self.dot_records(index);
            let Some(side_calib) = calib.sides.get_mut(*side) else {
                continue;
            };
            let mode = side_calib.mode;
            let fit = side_calib.gaze_fit;

            // Each dot's corrected gaze, and where it would have to be.
            let usable: Vec<([f32; 2], [f32; 2])> = records
                .iter()
                .filter_map(|record| {
                    record
                        .raw
                        .map(|raw| (fit.map_or(raw, |fit| fit.apply(raw)), record.target))
                })
                .collect();

            if usable.len() < MIN_PRECISE_RECENTER_DOTS {
                notes.push(format!(
                    "the {side} eye had only {} usable dots, so it kept its center",
                    usable.len()
                ));
            } else {
                for (a, axis) in ["x", "y"].iter().enumerate() {
                    let params = side_calib
                        .axes
                        .entry((*axis).to_owned())
                        .or_insert_with(|| AxisParams::default_for(Domain::Signed));
                    let offsets = usable.iter().map(|(corrected, target)| {
                        corrected[a] - params.centered_for(Domain::Signed, mode, target[a])
                    });

                    params.center = offsets.sum::<f32>() / usable.len() as f32;
                    *params = std::mem::take(params).normalized_for(Domain::Signed);
                }
                moved += 1;
            }

            run.eyes.push(EyeRun {
                recenter: records,
                ..eye_run(&calib, side)
            });
        }

        if moved > 0 {
            Ok((calib, notes, run))
        } else if notes.is_empty() {
            Err("no samples received".to_owned())
        } else {
            Err(notes.join("; "))
        }
    }

    /// Fits each eye's gaze to the dots. An eye without samples keeps what it has;
    /// the job fails only when no eye could be fitted.
    fn finish_dots(&self) -> Result<(ItemCalib, GazeRun), String> {
        let mut calib = self.base.clone();
        let mut run = self.empty_run();
        let mut fitted = 0;
        let mut problems = Vec::new();

        for (index, side) in EYE_SIDES.iter().enumerate() {
            let ticks = &self.dot_ticks[index];

            if ticks.is_empty() {
                continue;
            }

            let open = open_ticks(ticks);
            let records = self.dot_records(index);
            let dots: Vec<DotSample> = records
                .iter()
                .filter_map(|record| {
                    record.raw.map(|raw| DotSample {
                        raw,
                        target: record.target,
                    })
                })
                .collect();

            match gaze_fit::fit(&dots, self.full_scale_deg) {
                Ok(fit) => {
                    apply_dot_fit(
                        &mut calib,
                        side,
                        &fit,
                        &open,
                        &self.extra_lid_samples[index],
                    );
                    fitted += 1;
                }
                Err(message) => problems.push(format!("{side} eye: {message}")),
            }

            // Written after the fit, so it holds what the fit left on the side.
            run.eyes.push(EyeRun {
                dots: records,
                ..eye_run(&calib, side)
            });
        }

        if fitted > 0 {
            Ok((calib, run))
        } else if problems.is_empty() {
            Err("no samples received".to_owned())
        } else {
            Err(problems.join("; "))
        }
    }

    /// A run record with this job's full scale and no eyes yet.
    fn empty_run(&self) -> GazeRun {
        GazeRun {
            full_scale_deg: self.full_scale_deg,
            ..GazeRun::default()
        }
    }

    /// What eye `index` gave at each dot, in the order the dots were shown. The
    /// blinks go first, as for the fit.
    fn dot_records(&self, index: usize) -> Vec<DotRecord> {
        let ticks = &self.dot_ticks[index];
        let open = open_ticks(ticks);

        self.dots
            .iter()
            .enumerate()
            .map(|(window, dot)| {
                let samples = ticks.iter().filter(|tick| tick.window == window).count();
                let open: Vec<DotTick> = open
                    .iter()
                    .copied()
                    .filter(|tick| tick.window == window)
                    .collect();

                dot_record(dot.targets[index], samples, &open)
            })
            .collect()
    }

    /// Keeps each eye's raw lid with its raw gaze, when all three are live.
    fn collect_lid_samples(&mut self, outputs: &Outputs) {
        for (side, samples) in EYE_SIDES.iter().zip(&mut self.lid_samples) {
            let live = |item: &str, axis: &str| {
                outputs
                    .get(&AxisKey::new(item, side, axis))
                    .filter(|out| out.active)
                    .map(|out| out.raw)
            };

            if let (Some(lid), Some(x), Some(y)) = (
                live(EYELID_ITEM, "openness"),
                live(GAZE_ITEM, "x"),
                live(GAZE_ITEM, "y"),
            ) {
                samples.push((lid, [x, y]));
            }
        }
    }

    /// Learns each eye's lid open level by gaze, with the gaze read as the model reads
    /// it under the new calibration in `calib`. An eye with samples gets a new model,
    /// or none when they don't fit, since an old one would be in the old gaze units.
    ///
    /// The look-around drops the side's gaze fit, so the raw gaze is the corrected one.
    fn fit_lid_by_gaze(&self, calib: &mut ItemCalib) {
        for (side, samples) in EYE_SIDES.iter().zip(&self.lid_samples) {
            if samples.is_empty() {
                continue;
            }

            let Some(side_calib) = calib.sides.get_mut(*side) else {
                continue;
            };
            let (Some(x), Some(y)) = (side_calib.axes.get("x"), side_calib.axes.get("y")) else {
                continue;
            };

            let mapped: Vec<(f32, [f32; 2])> = samples
                .iter()
                .map(|&(lid, [raw_x, raw_y])| {
                    (lid, [lid::model_gaze(x, raw_x), lid::model_gaze(y, raw_y)])
                })
                .collect();

            side_calib.lid_by_gaze = lid::fit(&mapped);
        }
    }

    /// The closed and open values of an eyelid, as the `[closed, open]` range, its wide
    /// value when the eye opened clearly wider than open, and its relaxed ceiling.
    fn eyelid_fit(
        &self,
        timed: &[(f64, f32)],
        target: &Target,
    ) -> Result<([f32; 2], Option<f32>, f32), String> {
        let &[open_start, closed_start, wide_start] = self.eyelid_from.as_slice() else {
            return Err("not enough samples".to_owned());
        };

        let (open_from, open_to) = (open_start + EYELID_SETTLE_SEC, open_start + EYELID_OPEN_SEC);
        let open = window_median_values(timed, open_from, open_to);
        let ceiling = window_percentile(timed, open_from, open_to, OPEN_CEILING_PERCENTILE);
        let closed_from = closed_start + EYELID_SETTLE_SEC;
        let closed = window_median_values(
            timed,
            closed_from,
            (closed_from + EYELID_CLOSED_MEASURE_SEC).min(closed_start + EYELID_CLOSED_SEC),
        );

        let (Some(open), Some(closed), Some(ceiling)) = (open, closed, ceiling) else {
            return Err("not enough samples".to_owned());
        };

        // A reversed pair fails too: swapping it would turn the axis around.
        if open - closed < MIN_EYELID_SPAN || closed > MAX_CLOSED_SHARE * open {
            return Err(format!("the eye didn't seem to close on {}", target.side));
        }

        let wide = window_median_values(
            timed,
            wide_start + EYELID_SETTLE_SEC,
            wide_start + EYELID_WIDE_SEC,
        )
        .filter(|&wide| wide >= MIN_WIDE_RATIO * open);

        Ok(([closed, open], wide, ceiling))
    }
}

/// The ticks taken with the eye open: a tick whose lid is far below the eye's
/// median lid is a blink. Without lids, every tick counts.
fn open_ticks(ticks: &[DotTick]) -> Vec<DotTick> {
    let mut lids: Vec<f32> = ticks.iter().filter_map(|tick| tick.lid).collect();

    if lids.is_empty() {
        return ticks.to_vec();
    }

    lids.sort_by(f32::total_cmp);
    let floor = percentile(&lids, 0.5) * DOT_BLINK_SHARE;

    ticks
        .iter()
        .copied()
        .filter(|tick| tick.lid.is_none_or(|lid| lid >= floor))
        .collect()
}

/// The fences of the interquartile rule on each axis of `gaze`: a sample outside
/// either is a glance away or a bad frame.
fn dot_fences(gaze: &[[f32; 2]]) -> [(f32, f32); 2] {
    [0, 1].map(|a| {
        let values = sorted_axis(gaze, a);
        let (q1, q3) = (percentile(&values, 0.25), percentile(&values, 0.75));
        let reach = (q3 - q1) * DOT_IQR_REACH;

        (q1 - reach, q3 + reach)
    })
}

/// Axis `a` of `gaze`, sorted.
fn sorted_axis(gaze: &[[f32; 2]], a: usize) -> Vec<f32> {
    let mut values: Vec<f32> = gaze.iter().map(|g| g[a]).collect();
    values.sort_by(f32::total_cmp);

    values
}

/// The record of one dot from the ticks inside its window, `open` being those taken
/// with the eye open. The median raw gaze is taken after the samples outside the
/// interquartile fence of either axis are out; `None` with too few samples left.
fn dot_record(target: [f32; 2], samples: usize, open: &[DotTick]) -> DotRecord {
    let gaze: Vec<[f32; 2]> = open.iter().map(|tick| tick.gaze).collect();
    let fences = dot_fences(&gaze);
    let kept: Vec<&DotTick> = open
        .iter()
        .filter(|tick| (0..2).all(|a| tick.gaze[a] >= fences[a].0 && tick.gaze[a] <= fences[a].1))
        .collect();
    let kept_gaze: Vec<[f32; 2]> = kept.iter().map(|tick| tick.gaze).collect();

    let raw = (kept.len() >= MIN_DOT_SAMPLES)
        .then(|| [0, 1].map(|a| percentile(&sorted_axis(&kept_gaze, a), 0.5)));
    let iqr = [0, 1].map(|a| {
        let values = sorted_axis(&gaze, a);

        percentile(&values, 0.75) - percentile(&values, 0.25)
    });

    let mut lids: Vec<f32> = kept.iter().filter_map(|tick| tick.lid).collect();
    lids.sort_by(f32::total_cmp);

    DotRecord {
        target,
        raw,
        iqr,
        samples: samples as u32,
        kept: kept.len() as u32,
        lid: (!lids.is_empty()).then(|| percentile(&lids, 0.5)),
    }
}

/// An eye's entry in a run record, with the fit, curves and centers `calib` holds
/// for `side`, and no dots yet.
fn eye_run(calib: &ItemCalib, side: &str) -> EyeRun {
    let side_calib = calib.sides.get(side);
    let axis = |name: &str| side_calib.and_then(|side| side.axes.get(name));
    let curves = match (axis("x"), axis("y")) {
        (Some(x), Some(y)) => Some([x.curve.clone(), y.curve.clone()]),
        _ => None,
    };

    EyeRun {
        side: side.to_owned(),
        fit: side_calib.and_then(|side| side.gaze_fit),
        curves,
        center: ["x", "y"].map(|name| axis(name).map_or(0.0, |params| params.center)),
        ..EyeRun::default()
    }
}

/// The gaze output of raw gaze `raw` through a side's calibration: correction,
/// center, map and clamp, as the engine runs them without the filter.
fn gaze_output(side: &SideCalib, raw: [f32; 2]) -> [f32; 2] {
    let corrected = side.gaze_fit.map_or(raw, |fit| fit.apply(raw));

    [0, 1].map(|a| {
        let fallback = AxisParams::default_for(Domain::Signed);
        let params = side.axes.get(["x", "y"][a]).unwrap_or(&fallback);

        params.evaluate(Domain::Signed, side.mode, corrected[a] - params.center)
    })
}

/// Stores one eye's dot fit in `calib`: the correction, a graph map through its
/// curves with no center, and the lid model learned on the open ticks.
fn apply_dot_fit(
    calib: &mut ItemCalib,
    side: &str,
    fit: &EyeFit,
    open: &[DotTick],
    extra: &[(f32, [f32; 2])],
) {
    let side_calib = calib.sides.entry(side.to_owned()).or_default();

    side_calib.mode = MapMode::Graph;
    side_calib.gaze_fit = Some(fit.stage_a);

    // A check of the old fit says nothing about this one.
    side_calib.gaze_check = None;

    for (axis, curve) in ["x", "y"].iter().zip(&fit.curves) {
        let params = side_calib
            .axes
            .entry((*axis).to_owned())
            .or_insert_with(|| AxisParams::default_for(Domain::Signed));

        // The correction already puts the gaze in output units, so Simple mode, if
        // the user picks it, runs on the correction alone.
        params.center = 0.0;
        params.range = [-1.0, 1.0];
        params.curve = curve.clone();
        params.symmetric = false;
        *params = std::mem::take(params).normalized_for(Domain::Signed);
    }

    // The lid model reads the corrected gaze before the curves, as the engine gives
    // it: the correction, then the center 0 and range ±1 just set.
    let axes = ["x", "y"].map(|axis| side_calib.axes.get(axis).cloned().unwrap_or_default());
    let through = |gaze: [f32; 2]| {
        let u = fit.stage_a.apply(gaze);

        [
            lid::model_gaze(&axes[0], u[0]),
            lid::model_gaze(&axes[1], u[1]),
        ]
    };

    // A look-around before the dots covers the gaze more evenly, so its samples
    // join in; the lid model drops the blinks among them.
    let samples: Vec<(f32, [f32; 2])> = open
        .iter()
        .filter_map(|tick| tick.lid.map(|lid| (lid, through(tick.gaze))))
        .chain(extra.iter().map(|&(lid, gaze)| (lid, through(gaze))))
        .collect();

    if !samples.is_empty() {
        side_calib.lid_by_gaze = lid::fit(&samples);
    }
}

/// Every axis of the item that `keep` accepts, on every side.
fn targets_where(item: &Item, keep: impl Fn(&Axis) -> bool) -> Vec<Target> {
    item.sides
        .iter()
        .flat_map(|side| {
            // A derived axis follows its source, so there is nothing of its own to measure.
            item.axes
                .iter()
                .filter(|axis| !axis.derived && keep(axis))
                .map(|axis| Target {
                    side: side.id.clone(),
                    axis: axis.id.clone(),
                    domain: axis.domain,
                    centerable: axis.centerable,
                    samples: Vec::new(),
                })
        })
        .collect()
}

/// The centerable axes of the item, or an error when it has none.
fn centerable_targets(item: &Item) -> Result<Vec<Target>, JobError> {
    if !item.has_centerable_axis() {
        return Err(JobError::NoCenterableAxis(item.id.clone()));
    }

    Ok(targets_where(item, |axis| axis.centerable))
}

/// The unit-range axes of the item, or an error when it has none.
fn unit_targets(item: &Item) -> Result<Vec<Target>, JobError> {
    let targets = targets_where(item, |axis| axis.domain == Domain::Unit);

    if targets.is_empty() {
        return Err(JobError::NoUnitAxis(item.id.clone()));
    }

    Ok(targets)
}

/// The values of timed samples, in their order.
fn values_of(timed: &[(f64, f32)]) -> Vec<f32> {
    timed.iter().map(|&(_, v)| v).collect()
}

/// The median of the values taken in `[from, to)`, or `None` when a window has
/// fewer than [`MIN_EYELID_SAMPLES`] of them.
fn window_median_values(timed: &[(f64, f32)], from: f64, to: f64) -> Option<f32> {
    window_percentile(timed, from, to, 0.5)
}

/// The `at` percentile (0 to 1) of the values taken in `[from, to)`, or `None` when a
/// window has fewer than [`MIN_EYELID_SAMPLES`] of them.
fn window_percentile(timed: &[(f64, f32)], from: f64, to: f64, at: f32) -> Option<f32> {
    let mut values: Vec<f32> = timed
        .iter()
        .filter(|&&(t, _)| t >= from && t < to)
        .map(|&(_, v)| v)
        .collect();

    if values.len() < MIN_EYELID_SAMPLES {
        return None;
    }

    values.sort_by(f32::total_cmp);

    Some(percentile(&values, at))
}

/// The center (median) and range (2nd to 98th percentile around it) of a look-around.
fn look_around_fit(values: &mut [f32], target: &Target) -> Result<(f32, [f32; 2]), String> {
    if values.len() < MIN_LOOK_AROUND_SAMPLES {
        return Err("not enough samples".to_owned());
    }

    values.sort_by(f32::total_cmp);

    let center = percentile(values, 0.5);
    let lo = percentile(values, RANGE_LOW_PERCENTILE) - center;
    let hi = percentile(values, RANGE_HIGH_PERCENTILE) - center;

    if hi - lo < MIN_LOOK_AROUND_SPAN {
        return Err(format!(
            "not enough movement on {}/{}",
            target.side, target.axis
        ));
    }

    Ok((center, [lo, hi]))
}

/// The range of an expression: the 2nd and 98th percentiles. A signed axis gets
/// a symmetric range around its `center`, because a capture that moved only one
/// way would otherwise saturate on the other side of the map.
///
/// A centerable signed axis (the brow) has its rest measured by the recenter, so
/// each side is fitted on its own from the rest; a side the capture didn't move
/// keeps its `current` end. Raising further than lowering then can't stop the
/// lowered side from reaching its end.
fn expression_fit(
    values: &mut [f32],
    target: &Target,
    center: f32,
    current: [f32; 2],
) -> Result<[f32; 2], String> {
    if values.len() < MIN_LOOK_AROUND_SAMPLES {
        return Err("not enough samples".to_owned());
    }

    values.sort_by(f32::total_cmp);

    let low = percentile(values, RANGE_LOW_PERCENTILE);
    let high = percentile(values, RANGE_HIGH_PERCENTILE);

    let (movement, range) = match target.domain {
        Domain::Unit => (high - low, [low, high]),
        Domain::Signed if target.centerable => {
            let below = center - low;
            let above = high - center;
            let moved = |reach: f32| reach >= MIN_EXPRESSION_SPAN;

            (
                below.max(above),
                [
                    if moved(below) { -below } else { current[0] },
                    if moved(above) { above } else { current[1] },
                ],
            )
        }
        Domain::Signed => {
            let reach = (low - center).abs().max((high - center).abs());

            (reach, [-reach, reach])
        }
    };

    if movement < MIN_EXPRESSION_SPAN {
        return Err(format!(
            "not enough movement on {}/{}",
            target.side, target.axis
        ));
    }

    Ok(range)
}

/// Whole milliseconds, rounded up so a running job never shows zero.
fn millis(seconds: f64) -> u32 {
    (seconds * 1000.0).ceil() as u32
}

/// The `p` quantile (0 to 1) of ascending `sorted`, interpolating linearly.
/// Every caller checks for enough samples first; an empty slice gives 0.
fn percentile(sorted: &[f32], p: f32) -> f32 {
    let position = p * sorted.len().saturating_sub(1) as f32;
    let below = position.floor() as usize;
    let above = position.ceil() as usize;

    match (sorted.get(below), sorted.get(above)) {
        (Some(&low), Some(&high)) => low + (high - low) * (position - below as f32),
        _ => 0.0,
    }
}
