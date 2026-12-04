//! Timed calibration jobs (recenter, look around, eyelid, expression) driven by
//! engine outputs.

use serde::{Deserialize, Serialize};

use crate::engine::{AxisKey, EYE_SIDES, EYELID_ITEM, GAZE_ITEM, Outputs};
use crate::layout::{Axis, Domain, Item};
use crate::lid;
use crate::params::{AxisParams, Global, ItemCalib};

/// Window the recenter job averages over at the end of its countdown.
pub const RECENTER_SAMPLE_WINDOW_SEC: f64 = 0.25;

/// Smallest spread (p98 - p2) a look-around must show to be trusted.
pub const MIN_LOOK_AROUND_SPAN: f32 = 0.05;

/// Fewest samples a look-around needs to produce statistics.
pub const MIN_LOOK_AROUND_SAMPLES: usize = 10;

/// Length of an expression capture. Shorter than a look-around, since the user
/// can't hold a face expression for the 20 s look-around default.
pub const EXPRESSION_SEC: f64 = 8.0;

/// Smallest movement an expression must show to be trusted.
pub const MIN_EXPRESSION_SPAN: f32 = 0.05;

/// Countdown before the eyelid job records anything.
pub const EYELID_PREPARE_SEC: f64 = 2.0;

/// Length of the eyelid job's open window.
pub const EYELID_OPEN_SEC: f64 = 3.0;

/// Length of the eyelid job's closed window, settle time included.
pub const EYELID_CLOSED_SEC: f64 = 3.0;

/// Start of the closed window that is skipped: the lid still moves.
pub const EYELID_SETTLE_SEC: f64 = 0.75;

/// Fewest samples each eyelid window needs.
pub const MIN_EYELID_SAMPLES: usize = 5;

/// Smallest drop from open to closed an eyelid must show. Raw LEAP lids only
/// span about 0 to 0.4, so this rejects a lid that never really closed.
pub const MIN_EYELID_SPAN: f32 = 0.03;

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

    /// Measures center and range while the user looks around.
    LookAround,

    /// Measures the lid range while the user opens and then closes the eyes.
    Eyelid,

    /// Measures the range of an expression the user makes a few times.
    Expression,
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
}

/// Samples collected for one (side, axis).
struct Target {
    side: String,
    axis: String,
    domain: Domain,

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
}

impl Job {
    /// Starts a job on `item` at time `t`.
    ///
    /// `base` is the item's current calibration (the result keeps everything
    /// the job does not change) and `global` supplies the recenter and
    /// look-around durations.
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
                EYELID_PREPARE_SEC + EYELID_OPEN_SEC + EYELID_CLOSED_SEC,
                unit_targets(item)?,
            ),
            JobKind::Expression => (EXPRESSION_SEC, targets_where(item, |_| true)),
        };

        Ok(Self {
            kind,
            item: item.id.clone(),
            started: t,
            duration: seconds,
            base: base.clone(),
            targets,
            lid_samples: [Vec::new(), Vec::new()],
        })
    }

    /// Takes this tick's samples (`outputs`) and reports the progress.
    ///
    /// Call it once per engine tick with the outputs of that tick. After it
    /// returned `Done` or `Failed` the job is spent.
    pub fn advance(&mut self, t: f64, outputs: &Outputs) -> JobStep {
        // Collect first, so the final tick's sample counts.
        for (key, out) in outputs.item(&self.item) {
            // An inactive axis repeats an old value, which isn't a measurement.
            if !out.active {
                continue;
            }

            let target = self
                .targets
                .iter_mut()
                .find(|target| target.side == key.side && target.axis == key.axis);

            if let Some(target) = target {
                target.samples.push((t, out.raw));
            }
        }

        if self.kind == JobKind::LookAround && self.item == GAZE_ITEM {
            self.collect_lid_samples(outputs);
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

        let remaining = (self.end() - t).max(0.0);
        if remaining > 0.0 {
            let (phase, phase_end) = self.phase_at(t);

            return JobStep::Running(JobStatus {
                kind: self.kind,
                item: self.item.clone(),
                phase,
                remaining_ms: millis(remaining),
                phase_remaining_ms: millis((phase_end - t).max(0.0)),
            });
        }

        match self.finish() {
            Ok(calib) => JobStep::Done(JobResult {
                kind: self.kind,
                item: self.item.clone(),
                calib,
            }),
            Err(message) => JobStep::Failed { message },
        }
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
            JobKind::LookAround | JobKind::Expression => (JobPhase::Recording, self.end()),
            JobKind::Eyelid => {
                let open_from = self.started + EYELID_PREPARE_SEC;
                let closed_from = open_from + EYELID_OPEN_SEC;

                if t < open_from {
                    (JobPhase::Countdown, open_from)
                } else if t < closed_from {
                    (JobPhase::KeepOpen, closed_from)
                } else {
                    (JobPhase::CloseEyes, self.end())
                }
            }
        }
    }

    /// Computes the new calibration from the collected samples.
    fn finish(&self) -> Result<ItemCalib, String> {
        let mut calib = self.base.clone();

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

            let params = calib
                .sides
                .entry(target.side.clone())
                .or_default()
                .axes
                .entry(target.axis.clone())
                .or_insert_with(|| AxisParams::default_for(target.domain));

            match self.kind {
                JobKind::Recenter => {
                    if timed.is_empty() {
                        return Err("no samples received".to_owned());
                    }

                    // Centering on the mean of the raw value makes
                    // the centered value zero, whatever the old center was.
                    let sum: f32 = timed.iter().map(|&(_, v)| v).sum();
                    params.center = sum / timed.len() as f32;
                }
                JobKind::LookAround => {
                    let mut values = values_of(&timed);
                    let (center, range) = look_around_fit(&mut values, target)?;

                    params.center = center;
                    params.range = range;
                }
                JobKind::Expression => {
                    let mut values = values_of(&timed);
                    let range = expression_fit(&mut values, target, params.center)?;

                    // Unit axes have no center; the range alone places the values.
                    if target.domain == Domain::Unit {
                        params.center = 0.0;
                    }
                    params.range = range;
                }
                JobKind::Eyelid => {
                    params.center = 0.0;
                    params.range = self.eyelid_fit(&timed, target)?;
                }
            }

            *params = std::mem::take(params).normalized_for(target.domain);
        }

        if self.kind == JobKind::LookAround && self.item == GAZE_ITEM {
            self.fit_lid_by_gaze(&mut calib);
        }

        Ok(calib)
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

    /// Learns each eye's lid open level by gaze, with the gaze mapped by the new
    /// calibration in `calib`. An eye with samples gets a new model, or none when
    /// they don't fit, since an old one would be in the old gaze units.
    fn fit_lid_by_gaze(&self, calib: &mut ItemCalib) {
        for (side, samples) in EYE_SIDES.iter().zip(&self.lid_samples) {
            if samples.is_empty() {
                continue;
            }

            let Some(side_calib) = calib.sides.get_mut(*side) else {
                continue;
            };
            let mode = side_calib.mode;
            let (Some(x), Some(y)) = (side_calib.axes.get("x"), side_calib.axes.get("y")) else {
                continue;
            };

            let mapped: Vec<(f32, [f32; 2])> = samples
                .iter()
                .map(|&(lid, [raw_x, raw_y])| {
                    let gaze = [
                        x.evaluate(Domain::Signed, mode, raw_x - x.center),
                        y.evaluate(Domain::Signed, mode, raw_y - y.center),
                    ];

                    (lid, gaze)
                })
                .collect();

            side_calib.lid_by_gaze = lid::fit(&mapped);
        }
    }

    /// The closed and open values of an eyelid, as the `[closed, open]` range.
    fn eyelid_fit(&self, timed: &[(f64, f32)], target: &Target) -> Result<[f32; 2], String> {
        let open_from = self.started + EYELID_PREPARE_SEC;
        let open_to = open_from + EYELID_OPEN_SEC;
        let closed_from = open_to + EYELID_SETTLE_SEC;
        let closed_to = self.end();

        let open = window_median_values(timed, open_from, open_to);
        let closed = window_median_values(timed, closed_from, closed_to);

        let (Some(open), Some(closed)) = (open, closed) else {
            return Err("not enough samples".to_owned());
        };

        // A reversed pair fails too: swapping it would turn the axis around.
        if open - closed < MIN_EYELID_SPAN {
            return Err(format!("the eye didn't seem to close on {}", target.side));
        }

        Ok([closed, open])
    }
}

/// Every axis of the item that `keep` accepts, on every side.
fn targets_where(item: &Item, keep: impl Fn(&Axis) -> bool) -> Vec<Target> {
    item.sides
        .iter()
        .flat_map(|side| {
            item.axes
                .iter()
                .filter(|axis| keep(axis))
                .map(|axis| Target {
                    side: side.id.clone(),
                    axis: axis.id.clone(),
                    domain: axis.domain,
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
    let mut values: Vec<f32> = timed
        .iter()
        .filter(|&&(t, _)| t >= from && t < to)
        .map(|&(_, v)| v)
        .collect();

    if values.len() < MIN_EYELID_SAMPLES {
        return None;
    }

    values.sort_by(f32::total_cmp);

    Some(percentile(&values, 0.5))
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
fn expression_fit(values: &mut [f32], target: &Target, center: f32) -> Result<[f32; 2], String> {
    if values.len() < MIN_LOOK_AROUND_SAMPLES {
        return Err("not enough samples".to_owned());
    }

    values.sort_by(f32::total_cmp);

    let low = percentile(values, RANGE_LOW_PERCENTILE);
    let high = percentile(values, RANGE_HIGH_PERCENTILE);

    let (movement, range) = match target.domain {
        Domain::Unit => (high - low, [low, high]),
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
