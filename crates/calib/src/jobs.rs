//! Timed calibration jobs (recenter, look around) driven by engine outputs.

use serde::{Deserialize, Serialize};

use crate::engine::Outputs;
use crate::layout::{Domain, Item};
use crate::params::{AxisParams, Global, ItemCalib};

/// Window the recenter job averages over at the end of its countdown.
pub const RECENTER_SAMPLE_WINDOW_SEC: f64 = 0.25;

/// Smallest spread (p98 - p2) a look-around must show to be trusted.
pub const MIN_LOOK_AROUND_SPAN: f32 = 0.05;

/// Fewest samples a look-around needs to produce statistics.
pub const MIN_LOOK_AROUND_SAMPLES: usize = 10;

/// Lower percentile of the look-around range.
const RANGE_LOW_PERCENTILE: f32 = 0.02;

/// Upper percentile of the look-around range.
const RANGE_HIGH_PERCENTILE: f32 = 0.98;

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    /// Moves the center to where the user looks.
    Recenter,

    /// Measures center and range while the user looks around.
    LookAround,
}

/// Which part of the job is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobPhase {
    /// Waiting; the user gets ready.
    Countdown,

    /// Samples are being taken for the result.
    Recording,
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
}

/// Samples collected for one centerable (side, axis).
struct Target {
    side: String,
    axis: String,
    domain: Domain,

    /// Filtered values with the time they were taken.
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
}

impl Job {
    /// Starts a job on `item` at time `t`.
    ///
    /// `base` is the item's current calibration (the result keeps everything
    /// the job does not change) and `global` supplies the job's duration.
    pub fn start(
        kind: JobKind,
        item: &Item,
        base: &ItemCalib,
        global: &Global,
        t: f64,
    ) -> Result<Self, JobError> {
        if !item.has_centerable_axis() {
            return Err(JobError::NoCenterableAxis(item.id.clone()));
        }

        let seconds = match kind {
            JobKind::Recenter => global.recenter_delay_sec,
            JobKind::LookAround => global.auto_calibrate_sec,
        };

        let targets = item
            .sides
            .iter()
            .flat_map(|side| {
                item.axes
                    .iter()
                    .filter(|axis| axis.centerable)
                    .map(|axis| Target {
                        side: side.id.clone(),
                        axis: axis.id.clone(),
                        domain: axis.domain,
                        samples: Vec::new(),
                    })
            })
            .collect();

        Ok(Self {
            kind,
            item: item.id.clone(),
            started: t,
            duration: f64::from(seconds),
            base: base.clone(),
            targets,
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
                target.samples.push((t, out.filtered));
            }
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

        let remaining = (self.started + self.duration - t).max(0.0);
        if remaining > 0.0 {
            let phase = match self.kind {
                JobKind::LookAround => JobPhase::Recording,
                // The last moments of a recenter are the averaged ones.
                JobKind::Recenter if remaining <= RECENTER_SAMPLE_WINDOW_SEC => JobPhase::Recording,
                JobKind::Recenter => JobPhase::Countdown,
            };

            return JobStep::Running(JobStatus {
                kind: self.kind,
                item: self.item.clone(),
                phase,
                remaining_ms: (remaining * 1000.0).ceil() as u32,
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
            let mut values: Vec<f32> = target
                .samples
                .iter()
                .map(|&(_, v)| v)
                .filter(|v| v.is_finite())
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
                    if values.is_empty() {
                        return Err("no samples received".to_owned());
                    }

                    // Centering on the mean of the raw filtered value makes
                    // the centered value zero, whatever the old center was.
                    params.center = values.iter().sum::<f32>() / values.len() as f32;
                }
                JobKind::LookAround => {
                    if values.len() < MIN_LOOK_AROUND_SAMPLES {
                        return Err("not enough samples".to_owned());
                    }

                    values.sort_by(f32::total_cmp);

                    let center = percentile(&values, 0.5);
                    let lo = percentile(&values, RANGE_LOW_PERCENTILE) - center;
                    let hi = percentile(&values, RANGE_HIGH_PERCENTILE) - center;

                    if hi - lo < MIN_LOOK_AROUND_SPAN {
                        return Err(format!(
                            "not enough movement on {}/{}",
                            target.side, target.axis
                        ));
                    }

                    params.center = center;
                    params.range = [lo, hi];
                }
            }

            *params = std::mem::take(params).normalized_for(target.domain);
        }

        Ok(calib)
    }
}

/// The `p` quantile (0 to 1) of ascending `sorted`, interpolating linearly.
fn percentile(sorted: &[f32], p: f32) -> f32 {
    let position = p * (sorted.len() - 1) as f32;
    let below = position.floor() as usize;
    let above = position.ceil() as usize;

    sorted[below] + (sorted[above] - sorted[below]) * (position - below as f32)
}
