//! The calibration service: layout and calibration files, the background
//! engine that turns raw samples into calibrated values, timed calibration
//! jobs, and the live snapshots the UI watches.
//!
//! Samples come from tracking, or from a synthetic source that the Developer
//! section can switch to. The choice lasts until the app restarts, so generated
//! motion can never reach an avatar by surprise.
//!
//! Files in the state directory:
//!
//! - `calibration_layout.json` overrides the layout embedded in the binary.
//!   A broken override is ignored and reported as a warning.
//! - `calibration.json` holds the user's calibration. A corrupt file is moved
//!   to `calibration.json.corrupt` and the defaults take over.
//! - `gaze-runs/run-<ms>.json` keeps what each VR dot calibration, check and
//!   precise or fast recenter measured (`calib::GazeRun`), one file per run, named
//!   after the Unix time in milliseconds, while the Developer section's switch for
//!   them is on ([`CalibrationService::set_save_gaze_runs`]). Nothing in the app
//!   reads them; they are for comparing gaze fits offline
//!   (`crates/calib/examples/gaze_fit_eval.rs`). They are never deleted.
//!
//! With an empty state directory (the client failed to start) everything
//! stays in memory and no file is ever written.
//!
//! # Threading
//!
//! [`CalibrationService`] is plain shared state behind a mutex, so commands
//! and tests use it without any runtime. [`CalibrationService::spawn`] starts
//! ONE thread that owns the [`Runtime`] (engine, source, job stepping) and
//! drives it from two deadlines: the next source sample and the next engine
//! tick (`engineRateHz`). A tick that runs late never causes a
//! burst: the missed ticks are skipped. The thread lives for the whole
//! process and never blocks exit.
//!
//! Time `t` is in seconds since the service was created.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use calib::{
    Action, AutoMethod, AxisKey, Calibration, Engine, Global, ItemCalib, Job, JobKind, JobStatus,
    JobStep, Layout, MapMode, Outputs, RawSource, StepAt, SynthSource,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::state::lock;

/// Layout override file inside the state directory.
const LAYOUT_FILE: &str = "calibration_layout.json";

/// Calibration file inside the state directory.
const CALIBRATION_FILE: &str = "calibration.json";

/// Folder of the gaze run records inside the state directory.
pub const GAZE_RUNS_DIR: &str = "gaze-runs";

/// Suffix of the temporary file used for atomic saves.
const TEMP_SUFFIX: &str = ".tmp";

/// Suffix a corrupt calibration file is renamed with.
const CORRUPT_SUFFIX: &str = ".corrupt";

/// Allowed rate of the synthetic source in Hz.
pub const SIM_RATE_RANGE: (f32, f32) = (5.0, 120.0);

/// Rate of the synthetic source until a command changes it.
pub const DEFAULT_SIM_RATE_HZ: f32 = 30.0;

/// How often the tracking source is checked for new results. Each result brings
/// its own time, so this only limits how late it can reach the filter.
const TRACKING_POLL_HZ: f64 = 120.0;

/// Most preview frames per second. The engine can tick faster than a view needs.
const PREVIEW_MAX_HZ: f64 = 30.0;

/// Seed of the synthetic source, so every run shows the same motion.
const SYNTH_SEED: u64 = 0x5EED;

/// How long a finished job's result stays in the snapshots, in seconds.
pub const RESULT_HOLD_SEC: f64 = 1.0;

/// Length of the window the tick statistics cover, in seconds.
const STATS_WINDOW_SEC: f64 = 1.0;

/// Longest the runtime thread sleeps in one go, so a rate change takes effect
/// quickly even at a slow rate.
const MAX_SLEEP: Duration = Duration::from_millis(50);

/// Where the engine's samples come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InputSource {
    /// The models, on the cameras' frames.
    Tracking,

    /// Generated motion, for working without hardware.
    Simulated,
}

/// An action of the layout that the engine cannot run (yet).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnavailableAction {
    /// The item that offers the action.
    pub item: String,

    /// The action itself, as the layout spells it.
    pub kind: Action,
}

/// The layout plus what the UI needs to know about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutInfo {
    /// The layout in effect.
    pub layout: Layout,

    /// Why the override file was ignored, if it was.
    pub warning: Option<String>,

    /// Actions in the layout that cannot run.
    pub unavailable_actions: Vec<UnavailableAction>,
}

/// One change to the calibration, as the UI sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CalibrationEdit {
    /// Replaces the parameters of one axis.
    #[serde(rename_all = "camelCase")]
    Axis {
        /// Item id.
        item: String,
        /// Side id.
        side: String,
        /// Axis id.
        axis: String,
        /// The new parameters.
        params: calib::AxisParams,
    },

    /// Switches the map mode of one side.
    #[serde(rename_all = "camelCase")]
    Mode {
        /// Item id.
        item: String,
        /// Side id.
        side: String,
        /// The new mode.
        mode: MapMode,
    },

    /// Sets the left/right blend of an item.
    #[serde(rename_all = "camelCase")]
    LrSync {
        /// Item id.
        item: String,
        /// Blend strength, 0 to 1.
        value: f32,
    },

    /// Replaces the engine-wide settings.
    #[serde(rename_all = "camelCase")]
    Global {
        /// The new settings.
        global: Global,
    },

    /// Replaces the settings of the eye post stage.
    #[serde(rename_all = "camelCase")]
    Eye {
        /// The new settings.
        eye: calib::EyeSettings,
    },

    /// Sets the max divergence of an item, which must have left/right sync.
    #[serde(rename_all = "camelCase")]
    MaxDivergence {
        /// Item id.
        item: String,
        /// The new setting.
        max_divergence: calib::MaxDivergence,
    },

    /// Resets one side of an item to the defaults.
    #[serde(rename_all = "camelCase")]
    ResetSide {
        /// Item id.
        item: String,
        /// Side id.
        side: String,
    },

    /// Resets a whole item to the defaults.
    #[serde(rename_all = "camelCase")]
    ResetItem {
        /// Item id.
        item: String,
    },

    /// Resets one axis of one side to the defaults.
    #[serde(rename_all = "camelCase")]
    ResetAxis {
        /// Item id.
        item: String,
        /// Side id.
        side: String,
        /// Axis id.
        axis: String,
    },

    /// Sets the center of every centerable axis of an item back to 0.
    #[serde(rename_all = "camelCase")]
    ResetCenter {
        /// Item id.
        item: String,
    },
}

/// Timing figures for the Developer view.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationStats {
    /// Mean duration of an engine tick over the last second, in microseconds.
    pub tick_mean_us: f32,

    /// Longest tick over the last second, in microseconds.
    pub tick_max_us: u32,

    /// Configured engine rate.
    pub engine_rate_hz: f32,

    /// Configured rate of the synthetic source.
    pub sim_rate_hz: f32,

    /// The source chosen for the engine.
    pub input_source: InputSource,
}

/// Outcome of a finished job, shown to the UI for [`RESULT_HOLD_SEC`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobOutcome {
    /// What the job did.
    pub kind: JobKind,

    /// Whether the new calibration was applied.
    pub ok: bool,

    /// Why the job failed, or on success what went less than well (such as an eye that
    /// didn't seem to open wide); `None` on a clean success.
    pub message: Option<String>,
}

/// The values of one axis, in every stage of the pipeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisSnapshot {
    /// Axis id.
    pub axis: String,

    /// The stages: `raw`, `centered`, `mapped`, `value` and `final`.
    #[serde(flatten)]
    pub output: calib::AxisOutput,
}

/// The axes of one side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideSnapshot {
    /// Side id.
    pub side: String,

    /// Axes in layout order.
    pub axes: Vec<AxisSnapshot>,
}

/// What the UI receives on every engine tick for the item it watches.
///
/// `job` is the running job (of any item, so the UI can disable its buttons).
/// `job_result` is present only in snapshots of the job's own item, for
/// [`RESULT_HOLD_SEC`] after the job ended, so a UI cannot miss it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSnapshot {
    /// The watched item.
    pub item: String,

    /// Sides in layout order.
    pub sides: Vec<SideSnapshot>,

    /// The running job, if any.
    pub job: Option<JobStatus>,

    /// The job that just ended, if any.
    pub job_result: Option<JobOutcome>,

    /// Where the values come from.
    pub input_source: InputSource,
}

/// Who receives the live snapshots.
struct Watcher {
    /// Distinguishes this subscription from a later one, so a failed send to
    /// an old channel cannot clear a newer watcher.
    id: u64,
    item: String,
    channel: Channel<LiveSnapshot>,
}

/// What the preview receives: one value per name that [`CalibrationService::subscribe_preview`]
/// returned, `None` while there is nothing to show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFrame {
    /// The values, in the order of the names.
    pub values: Vec<Option<f32>>,
}

/// Who receives the preview frames. Apart from the [`Watcher`], because the preview
/// is on screen while an item is being watched.
struct PreviewWatcher {
    /// Distinguishes this subscription from a later one, as in [`Watcher`].
    id: u64,
    channel: Channel<PreviewFrame>,

    /// The earliest time of the next frame.
    next_due: f64,
}

/// The job that is running and what the snapshots say about it.
struct ActiveJob {
    /// Distinguishes this job from a later one, for whoever follows it.
    id: u64,
    job: Job,
    kind: JobKind,
    item: String,
    status: Option<JobStatus>,
}

/// A job outcome waiting out its display window.
struct RecentResult {
    item: String,
    outcome: JobOutcome,
    until: f64,
}

/// Everything that changes while the app runs.
struct Inner {
    calibration: Calibration,

    /// The item's calibration before the last job changed it.
    undo: BTreeMap<String, ItemCalib>,

    /// Items whose filters the runtime must restart before its next tick.
    reset_items: BTreeSet<String>,

    watcher: Option<Watcher>,
    preview: Option<PreviewWatcher>,

    /// Ids of both kinds of subscription.
    next_watcher_id: u64,
    next_job_id: u64,
    job: Option<ActiveJob>,
    recent: Option<RecentResult>,
    sim_rate_hz: f32,
    input_source: InputSource,

    /// `(time, duration in microseconds)` of the ticks in the stats window.
    tick_samples: VecDeque<(f64, u32)>,

    /// Each eye's final gaze at the last tick; see [`CalibrationService::gaze`].
    gaze: [Option<[f32; 2]>; 2],
}

impl Inner {
    /// Ends the job running on `item`, if any: the calibration it started from is
    /// gone, so what it measures would no longer fit.
    fn end_job_on(&mut self, item: &str) {
        if self.job.as_ref().is_some_and(|active| active.item == item) {
            self.job = None;
        }
    }
}

/// State shared by the service handle and the runtime thread.
struct Shared {
    layout: Layout,
    warning: Option<String>,
    unavailable: Vec<UnavailableAction>,

    /// Empty means "memory only".
    dir: PathBuf,

    epoch: Instant,
    inner: Mutex<Inner>,

    /// Set once, before the engine starts. Only the first call counts.
    output_sink: OnceLock<OutputSink>,

    /// Whether gaze runs are kept as files; off unless a developer turns it on.
    save_gaze_runs: AtomicBool,
}

/// Receives each tick's outputs. The OSC sender is one.
pub type OutputSink = Arc<dyn Fn(&Outputs) + Send + Sync>;

/// Handle to the calibration state; cheap to share between commands.
#[derive(Clone)]
pub struct CalibrationService {
    shared: Arc<Shared>,
}

impl CalibrationService {
    /// Loads layout and calibration from `dir`; an empty `dir` keeps
    /// everything in memory.
    pub fn new(dir: &Path) -> Self {
        let persistent = !dir.as_os_str().is_empty();

        let (layout, warning) = if persistent {
            load_layout(dir)
        } else {
            (Layout::embedded(), None)
        };
        let warning = warning.or_else(|| untracked_axes_warning(&layout));
        let calibration = if persistent {
            load_calibration(dir)
        } else {
            Calibration::default()
        }
        .resolve(&layout);

        let unavailable = layout
            .items()
            .flat_map(|item| {
                item.actions
                    .iter()
                    .filter(|action| job_kind_of(action).is_none())
                    .map(|action| UnavailableAction {
                        item: item.id.clone(),
                        kind: action.clone(),
                    })
            })
            .collect();

        Self {
            shared: Arc::new(Shared {
                layout,
                warning,
                unavailable,
                dir: dir.to_owned(),
                save_gaze_runs: AtomicBool::new(false),
                epoch: Instant::now(),
                inner: Mutex::new(Inner {
                    calibration,
                    undo: BTreeMap::new(),
                    reset_items: BTreeSet::new(),
                    watcher: None,
                    preview: None,
                    next_watcher_id: 0,
                    next_job_id: 0,
                    job: None,
                    recent: None,
                    sim_rate_hz: DEFAULT_SIM_RATE_HZ,
                    input_source: InputSource::Tracking,
                    tick_samples: VecDeque::new(),
                    gaze: [None; 2],
                }),
                output_sink: OnceLock::new(),
            }),
        }
    }

    /// Each eye's gaze (left, right) as the avatar got it at the last tick, in output
    /// units, with the gaze full scale in degrees; `None` for an eye not tracked.
    pub fn gaze(&self) -> ([Option<[f32; 2]>; 2], f32) {
        let inner = lock(&self.shared.inner);

        (inner.gaze, inner.calibration.eye.gaze_full_scale_deg)
    }

    /// Sets where each tick's outputs go. Only the first call counts.
    pub fn set_output_sink(&self, sink: OutputSink) {
        let _ = self.shared.output_sink.set(sink);
    }

    /// Turns keeping the gaze runs as files on or off; off from the start.
    pub fn set_save_gaze_runs(&self, save: bool) {
        self.shared.save_gaze_runs.store(save, Ordering::Relaxed);
    }

    /// The layout, its warning and the actions that cannot run.
    pub fn layout_info(&self) -> LayoutInfo {
        LayoutInfo {
            layout: self.shared.layout.clone(),
            warning: self.shared.warning.clone(),
            unavailable_actions: self.shared.unavailable.clone(),
        }
    }

    /// The current calibration.
    pub fn calibration(&self) -> Calibration {
        lock(&self.shared.inner).calibration.clone()
    }

    /// When the engine's clock started.
    pub fn epoch(&self) -> Instant {
        self.shared.epoch
    }

    /// Seconds since the service was created.
    pub fn now(&self) -> f64 {
        self.shared.epoch.elapsed().as_secs_f64()
    }

    /// Applies, normalises, stores and persists one edit; returns the whole
    /// calibration. Editing an item drops its undo snapshot.
    ///
    /// A job running on the item goes on and later changes only what it measured
    /// (see [`Job::merge_into`]). Resetting the item or a side ends the job.
    ///
    /// Like the UI settings, the edit stays in memory even if saving fails.
    ///
    /// With `persist` false the change applies at once but is not written to
    /// disk; sliders send those while dragging and a persisted edit on release,
    /// so the file is written once per gesture instead of at frame rate.
    pub fn edit(&self, edit: CalibrationEdit, persist: bool) -> Result<Calibration, String> {
        let shared = &self.shared;

        // Checked before anything changes, so a rejected edit has no effect.
        shared.check_edit(&edit)?;

        let mut guard = lock(&shared.inner);
        let inner = &mut *guard;

        match edit {
            CalibrationEdit::Axis {
                item,
                side,
                axis,
                params,
            } => {
                inner.undo.remove(&item);
                inner
                    .calibration
                    .items
                    .entry(item)
                    .or_default()
                    .sides
                    .entry(side)
                    .or_default()
                    .axes
                    .insert(axis, params);
            }
            CalibrationEdit::Mode { item, side, mode } => {
                inner.undo.remove(&item);
                inner
                    .calibration
                    .items
                    .entry(item)
                    .or_default()
                    .sides
                    .entry(side)
                    .or_default()
                    .mode = mode;
            }
            CalibrationEdit::LrSync { item, value } => {
                inner.undo.remove(&item);
                inner.calibration.items.entry(item).or_default().lr_sync = value;
            }
            CalibrationEdit::Global { global } => inner.calibration.global = global,
            CalibrationEdit::Eye { eye } => inner.calibration.eye = eye,
            CalibrationEdit::MaxDivergence {
                item,
                max_divergence,
            } => {
                inner.undo.remove(&item);
                inner
                    .calibration
                    .items
                    .entry(item)
                    .or_default()
                    .max_divergence = max_divergence;
            }
            CalibrationEdit::ResetSide { item, side } => {
                inner.undo.remove(&item);
                inner.end_job_on(&item);

                // `resolve` refills the removed side with defaults.
                if let Some(entry) = inner.calibration.items.get_mut(&item) {
                    entry.sides.remove(&side);
                }
            }
            CalibrationEdit::ResetItem { item } => {
                inner.undo.remove(&item);
                inner.end_job_on(&item);
                inner.calibration.items.remove(&item);
            }
            CalibrationEdit::ResetAxis { item, side, axis } => {
                inner.undo.remove(&item);

                // `resolve` refills the removed axis with defaults.
                if let Some(entry) = inner
                    .calibration
                    .items
                    .get_mut(&item)
                    .and_then(|entry| entry.sides.get_mut(&side))
                {
                    entry.axes.remove(&axis);
                }
            }
            CalibrationEdit::ResetCenter { item } => {
                inner.undo.remove(&item);

                // Only centerable axes have a center; the others keep theirs (always 0).
                let centerable: Vec<&str> = shared
                    .layout
                    .item(&item)
                    .map(|entry| {
                        entry
                            .axes
                            .iter()
                            .filter(|axis| axis.centerable)
                            .map(|axis| axis.id.as_str())
                            .collect()
                    })
                    .unwrap_or_default();

                if let Some(entry) = inner.calibration.items.get_mut(&item) {
                    for side in entry.sides.values_mut() {
                        for (id, params) in side.axes.iter_mut() {
                            if centerable.contains(&id.as_str()) {
                                params.center = 0.0;
                            }
                        }
                    }
                }
            }
        }

        inner.calibration = std::mem::take(&mut inner.calibration).resolve(&shared.layout);

        let stored = inner.calibration.clone();
        if persist {
            shared.persist(&stored)?;
        }

        Ok(stored)
    }

    /// Sets the rate of the synthetic source (not persisted).
    pub fn set_sim_rate(&self, hz: f32) -> Result<(), String> {
        if !hz.is_finite() {
            return Err("the rate must be a number".to_owned());
        }

        lock(&self.shared.inner).sim_rate_hz = hz.clamp(SIM_RATE_RANGE.0, SIM_RATE_RANGE.1);

        Ok(())
    }

    /// Chooses where the engine's samples come from.
    pub fn set_input_source(&self, source: InputSource) {
        lock(&self.shared.inner).input_source = source;
    }

    /// Timing figures of the engine over the last second.
    pub fn stats(&self) -> CalibrationStats {
        let inner = lock(&self.shared.inner);
        let samples = &inner.tick_samples;

        let max = samples.iter().map(|&(_, us)| us).max().unwrap_or(0);
        let mean = if samples.is_empty() {
            0.0
        } else {
            samples.iter().map(|&(_, us)| us as f32).sum::<f32>() / samples.len() as f32
        };

        CalibrationStats {
            tick_mean_us: mean,
            tick_max_us: max,
            engine_rate_hz: inner.calibration.global.engine_rate_hz,
            sim_rate_hz: inner.sim_rate_hz,
            input_source: inner.input_source,
        }
    }

    /// Makes `channel` receive the live snapshots of `item`, replacing any
    /// earlier watcher.
    pub fn watch(&self, item: &str, channel: Channel<LiveSnapshot>) -> Result<(), String> {
        self.shared.require_item(item)?;

        let mut inner = lock(&self.shared.inner);
        let id = inner.next_watcher_id;

        inner.next_watcher_id += 1;
        inner.watcher = Some(Watcher {
            id,
            item: item.to_owned(),
            channel,
        });

        Ok(())
    }

    /// Stops the snapshots; succeeds when nobody watches.
    pub fn unwatch(&self) {
        lock(&self.shared.inner).watcher = None;
    }

    /// Makes `channel` receive preview frames, replacing any earlier subscriber, and
    /// returns the names of the values in each frame.
    pub fn subscribe_preview(&self, channel: Channel<PreviewFrame>) -> Vec<String> {
        let mut inner = lock(&self.shared.inner);
        let id = inner.next_watcher_id;

        inner.next_watcher_id += 1;
        inner.preview = Some(PreviewWatcher {
            id,
            channel,
            next_due: 0.0,
        });

        tracking::preview::names()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// Stops the preview frames; succeeds when nobody receives them.
    pub fn unsubscribe_preview(&self) {
        lock(&self.shared.inner).preview = None;
    }

    /// Starts a job on `item` now.
    pub fn start_job(&self, item: &str, kind: JobKind) -> Result<(), String> {
        self.start_job_at(item, kind, self.now())
    }

    /// Starts a job on `item` at service time `t`. Tests use this to run jobs
    /// on an injected clock.
    pub fn start_job_at(&self, item: &str, kind: JobKind, t: f64) -> Result<(), String> {
        let layout_item = self.shared.require_item(item)?;

        // The item must offer the matching action, and the engine must run it.
        let offered = layout_item
            .actions
            .iter()
            .any(|action| job_kind_of(action) == Some(kind));
        if !offered {
            return Err(format!("item {item:?} does not offer {kind:?}"));
        }

        self.start_job_with(item, kind, |layout_item, base, calibration| {
            Job::start(kind, layout_item, base, &calibration.global, t)
        })
        .map(drop)
    }

    /// Starts the job `make` builds on `item`, from the item, its calibration and
    /// the whole calibration. Unlike [`Self::start_job_at`] it doesn't ask the
    /// layout, so the VR calibration can run jobs no action names. Returns the job's id,
    /// for [`Self::job_step`] and [`Self::fail_job`].
    pub fn start_job_with(
        &self,
        item: &str,
        kind: JobKind,
        make: impl FnOnce(&calib::Item, &ItemCalib, &Calibration) -> Result<Job, calib::JobError>,
    ) -> Result<u64, String> {
        let layout_item = self.shared.require_item(item)?;
        let mut inner = lock(&self.shared.inner);
        if let Some(active) = &inner.job {
            return Err(format!(
                "a calibration job is already running on {:?}",
                active.item
            ));
        }

        let base = inner
            .calibration
            .items
            .get(item)
            .cloned()
            .unwrap_or_default();
        let job =
            make(layout_item, &base, &inner.calibration).map_err(|error| error.to_string())?;

        let id = inner.next_job_id;

        inner.next_job_id += 1;
        inner.recent = None;
        inner.job = Some(ActiveJob {
            id,
            job,
            kind,
            item: item.to_owned(),
            status: None,
        });

        Ok(id)
    }

    /// Begins the step the running job waits with, now: the user has read what it asks
    /// for. False when no job waits (see [`Job::confirm`]).
    pub fn confirm_step(&self) -> bool {
        self.confirm_step_at(self.now())
    }

    /// Begins the step the running job waits with at service time `t`, for tests with an
    /// injected clock.
    pub fn confirm_step_at(&self, t: f64) -> bool {
        lock(&self.shared.inner)
            .job
            .as_mut()
            .is_some_and(|active| active.job.confirm(t))
    }

    /// Where the job `id` is among its steps, in service time; `None` once it is over.
    pub fn job_step(&self, id: u64) -> Option<StepAt> {
        lock(&self.shared.inner)
            .job
            .as_ref()
            .filter(|active| active.id == id)
            .and_then(|active| active.job.step())
    }

    /// Ends the job `id` as failed because of `message`; nothing when it is over.
    pub fn fail_job(&self, id: u64, message: &str) {
        let until = self.now() + RESULT_HOLD_SEC;
        let mut inner = lock(&self.shared.inner);

        if let Some(active) = inner.job.take_if(|active| active.id == id) {
            inner.recent = Some(RecentResult {
                item: active.item,
                outcome: JobOutcome {
                    kind: active.kind,
                    ok: false,
                    message: Some(message.to_owned()),
                },
                until,
            });
        }
    }

    /// Abandons the running job; succeeds when none runs.
    pub fn cancel_job(&self) {
        lock(&self.shared.inner).job = None;
    }

    /// Restores `item` to what it was before its last job.
    pub fn undo_job(&self, item: &str) -> Result<Calibration, String> {
        self.shared.require_item(item)?;

        let mut guard = lock(&self.shared.inner);
        let inner = &mut *guard;

        let previous = inner
            .undo
            .remove(item)
            .ok_or_else(|| format!("nothing to undo for item {item:?}"))?;

        inner.end_job_on(item);
        inner.calibration.items.insert(item.to_owned(), previous);
        inner.calibration = std::mem::take(&mut inner.calibration).resolve(&self.shared.layout);

        let stored = inner.calibration.clone();
        self.shared.persist(&stored)?;

        Ok(stored)
    }

    /// Replaces the calibration of `items` and returns what they had. An item
    /// missing from `replacement` goes back to its default. Items the layout
    /// does not have are skipped.
    ///
    /// A running job on one of the items is canceled, its undo snapshot is
    /// dropped, and its filters restart, so a replayed value from the old model
    /// can't come back. Nothing changes when saving fails.
    pub fn swap_items(
        &self,
        items: &[&str],
        replacement: &BTreeMap<String, ItemCalib>,
    ) -> Result<BTreeMap<String, ItemCalib>, String> {
        let shared = &self.shared;
        let known: Vec<&str> = items
            .iter()
            .copied()
            .filter(|id| shared.layout.item(id).is_some())
            .collect();

        let mut guard = lock(&shared.inner);
        let inner = &mut *guard;

        // Built on a copy first, so a failed save leaves the live calibration alone.
        let mut next = inner.calibration.clone();
        let mut previous = BTreeMap::new();

        for &id in &known {
            if let Some(calib) = next.items.get(id) {
                previous.insert(id.to_owned(), calib.clone());
            }

            next.items.insert(
                id.to_owned(),
                replacement.get(id).cloned().unwrap_or_default(),
            );
        }

        let next = std::mem::take(&mut next).resolve(&shared.layout);
        shared.persist(&next)?;

        inner.calibration = next;

        for &id in &known {
            inner.undo.remove(id);
            inner.reset_items.insert(id.to_owned());
        }

        if inner
            .job
            .as_ref()
            .is_some_and(|active| known.contains(&active.item.as_str()))
        {
            inner.job = None;
        }
        if inner
            .recent
            .as_ref()
            .is_some_and(|recent| known.contains(&recent.item.as_str()))
        {
            inner.recent = None;
        }

        Ok(previous)
    }

    /// Builds a runtime with only the synthetic source; [`Runtime::tick`] and
    /// [`Runtime::sample`] can be driven by hand with injected time.
    pub fn runtime(&self, seed: u64) -> Runtime {
        Runtime {
            shared: Arc::clone(&self.shared),
            engine: Engine::new(&self.shared.layout),
            synth: Box::new(SynthSource::new(&self.shared.layout, seed)),
            tracking: None,
            current: InputSource::Simulated,
        }
    }

    /// Builds a runtime that can also take its samples from `tracking`.
    pub fn runtime_with_tracking(&self, seed: u64, tracking: Box<dyn RawSource>) -> Runtime {
        Runtime {
            tracking: Some(tracking),
            ..self.runtime(seed)
        }
    }

    /// Starts the background thread that runs the engine on the real clock.
    /// Call it once.
    pub fn spawn(&self, tracking: Box<dyn RawSource>) {
        let runtime = self.runtime_with_tracking(SYNTH_SEED, tracking);

        let spawned = thread::Builder::new()
            .name("calibration-engine".to_owned())
            .spawn(move || runtime.run());
        if let Err(error) = spawned {
            tracing::error!("cannot start the calibration engine: {error}");
        }
    }
}

impl Shared {
    /// The layout item `id`, or an error naming it.
    fn require_item(&self, id: &str) -> Result<&calib::Item, String> {
        self.layout
            .item(id)
            .ok_or_else(|| format!("unknown calibration item {id:?}"))
    }

    /// Rejects edits that name things the layout does not have.
    fn check_edit(&self, edit: &CalibrationEdit) -> Result<(), String> {
        let side_of = |item: &calib::Item, side: &str| {
            if item.sides.iter().any(|s| s.id == side) {
                Ok(())
            } else {
                Err(format!("item {:?} has no side {side:?}", item.id))
            }
        };

        match edit {
            CalibrationEdit::Axis {
                item, side, axis, ..
            } => {
                let item = self.require_item(item)?;

                side_of(item, side)?;
                item.axis(axis)
                    .map(|_| ())
                    .ok_or_else(|| format!("item {:?} has no axis {axis:?}", item.id))
            }
            CalibrationEdit::Mode { item, side, .. }
            | CalibrationEdit::ResetSide { item, side } => side_of(self.require_item(item)?, side),
            CalibrationEdit::LrSync { item, .. } => {
                let item = self.require_item(item)?;

                if item.lr_sync {
                    Ok(())
                } else {
                    Err(format!("item {:?} has no left/right sync", item.id))
                }
            }
            CalibrationEdit::MaxDivergence { item, .. } => {
                let item = self.require_item(item)?;

                // Gaze is blended by the eye stage, not by left/right sync.
                if item.id == "gaze" {
                    Err("gaze has no max divergence: the eye settings control it".to_owned())
                } else if item.lr_sync {
                    Ok(())
                } else {
                    Err(format!("item {:?} has no left/right sync", item.id))
                }
            }
            CalibrationEdit::Eye { .. } => Ok(()),
            CalibrationEdit::ResetAxis { item, side, axis } => {
                let item = self.require_item(item)?;

                side_of(item, side)?;
                item.axis(axis)
                    .map(|_| ())
                    .ok_or_else(|| format!("item {:?} has no axis {axis:?}", item.id))
            }
            CalibrationEdit::ResetItem { item } | CalibrationEdit::ResetCenter { item } => {
                self.require_item(item).map(|_| ())
            }
            CalibrationEdit::Global { .. } => Ok(()),
        }
    }

    /// Saves `calibration` unless the service is memory-only.
    fn persist(&self, calibration: &Calibration) -> Result<(), String> {
        if self.dir.as_os_str().is_empty() {
            return Ok(());
        }

        save_calibration(&self.dir, calibration)
            .map_err(|error| format!("cannot save the calibration: {error}"))
    }

    /// Keeps `run` as a new file in [`GAZE_RUNS_DIR`]; nothing without a state
    /// directory or while saving is off. An existing file is never overwritten.
    fn save_gaze_run(&self, run: &calib::GazeRun) -> Result<(), String> {
        if self.dir.as_os_str().is_empty() || !self.save_gaze_runs.load(Ordering::Relaxed) {
            return Ok(());
        }

        save_gaze_run(&self.dir.join(GAZE_RUNS_DIR), run)
            .map_err(|error| format!("cannot save the gaze run: {error}"))
    }
}

/// Owns the engine and the source; steps them with explicit time.
pub struct Runtime {
    shared: Arc<Shared>,
    engine: Engine,
    synth: Box<dyn RawSource>,

    /// `None` when built for tests that only use the synthetic source.
    tracking: Option<Box<dyn RawSource>>,

    /// The source the engine's filters hold values from.
    current: InputSource,
}

impl Runtime {
    /// Takes what the chosen source has at time `t` into the engine.
    pub fn sample(&mut self, t: f64) {
        let wanted = lock(&self.shared.inner).input_source;

        // Values of one source mean nothing to the filters of the other.
        let source = match (&mut self.tracking, wanted) {
            (Some(tracking), InputSource::Tracking) => {
                if self.current != InputSource::Tracking {
                    self.current = InputSource::Tracking;
                    self.engine.reset_all();
                }

                tracking
            }
            _ => {
                if self.current != InputSource::Simulated {
                    self.current = InputSource::Simulated;
                    self.engine.reset_all();
                }

                &mut self.synth
            }
        };

        let samples = source.drain(t);

        // The mask comes first, so a sample of an axis that just came back counts.
        self.engine.set_active(source.active());

        // The engine maps samples as they come in, so it needs the calibration here.
        let inner = lock(&self.shared.inner);
        for (time, frame) in &samples {
            self.engine.ingest(frame, *time, &inner.calibration);
        }
    }

    /// Runs one engine tick at time `t`: evaluates the pipeline, advances the
    /// job and builds the snapshot of the watched item. Returns the snapshot
    /// it delivered (or tried to deliver).
    pub fn tick(&mut self, t: f64) -> Option<LiveSnapshot> {
        let started = Instant::now();
        let shared = Arc::clone(&self.shared);

        let (snapshot, watcher, preview) = {
            let mut guard = lock(&shared.inner);
            let inner = &mut *guard;

            // Filters of swapped items restart before this tick samples them.
            for id in std::mem::take(&mut inner.reset_items) {
                self.engine.reset_item(&id);
            }

            let outputs = self.engine.tick(t, &inner.calibration);

            // Safe under the lock: the sink copies the values and does no socket work.
            if let Some(sink) = shared.output_sink.get() {
                sink(&outputs);
            }

            inner.gaze = ["left", "right"].map(|side| {
                let axis = |axis: &str| {
                    outputs
                        .get(&AxisKey::new("gaze", side, axis))
                        .filter(|out| out.active && out.final_value.is_finite())
                        .map(|out| out.final_value)
                };

                axis("x").zip(axis("y")).map(|(x, y)| [x, y])
            });

            advance_job(&shared, inner, t, &outputs);

            // The result is shown for a fixed window and then dropped.
            if inner.recent.as_ref().is_some_and(|r| t >= r.until) {
                inner.recent = None;
            }

            let snapshot = inner
                .watcher
                .as_ref()
                .map(|watcher| snapshot_of(&watcher.item, &outputs, inner, self.current));

            // Rolling window of tick durations, measured before the send so a
            // slow webview does not look like a slow engine.
            let micros = started.elapsed().as_micros().min(u128::from(u32::MAX)) as u32;
            inner.tick_samples.push_back((t, micros));
            while inner
                .tick_samples
                .front()
                .is_some_and(|&(ts, _)| t - ts > STATS_WINDOW_SEC)
            {
                inner.tick_samples.pop_front();
            }

            let watcher = inner.watcher.as_ref().map(|w| (w.id, w.channel.clone()));

            let preview = inner
                .preview
                .as_mut()
                .filter(|preview| t >= preview.next_due)
                .map(|preview| {
                    preview.next_due = skip_ahead(preview.next_due, 1.0 / PREVIEW_MAX_HZ, t);

                    let frame = PreviewFrame {
                        values: tracking::preview::values(&outputs),
                    };

                    (preview.id, preview.channel.clone(), frame)
                });

            (snapshot, watcher, preview)
        };

        // Sent outside the lock so a slow channel cannot stall the commands.
        if let Some((id, channel, frame)) = preview
            && channel.send(frame).is_err()
        {
            let mut inner = lock(&shared.inner);

            if inner.preview.as_ref().is_some_and(|p| p.id == id) {
                inner.preview = None;
            }
        }

        if let (Some(snapshot), Some((id, channel))) = (&snapshot, watcher)
            && channel.send(snapshot.clone()).is_err()
        {
            // The webview went away; it watches again when it is back.
            let mut inner = lock(&shared.inner);

            if inner.watcher.as_ref().is_some_and(|w| w.id == id) {
                inner.watcher = None;
            }
        }

        snapshot
    }

    /// Runs forever on the real clock: samples at `sim_rate_hz` or
    /// [`TRACKING_POLL_HZ`], ticks at `engineRateHz`, skipping missed deadlines
    /// instead of bursting.
    pub fn run(mut self) {
        let shared = Arc::clone(&self.shared);
        let mut next_sample = 0.0_f64;
        let mut next_tick = 0.0_f64;
        let mut sample_period = 0.0_f64;
        let mut tick_period = 0.0_f64;

        loop {
            let t = shared.epoch.elapsed().as_secs_f64();

            let (sample_hz, engine_hz) = {
                let inner = lock(&shared.inner);
                let sample_hz = match inner.input_source {
                    InputSource::Tracking => TRACKING_POLL_HZ,
                    InputSource::Simulated => f64::from(inner.sim_rate_hz),
                };

                (sample_hz, inner.calibration.global.engine_rate_hz)
            };
            let new_sample_period = 1.0 / sample_hz;
            let new_tick_period = 1.0 / f64::from(engine_hz);

            // A changed rate pulls the next deadline in, never pushes it out,
            // so the new interval is in effect by the next tick at the latest.
            if new_sample_period != sample_period {
                sample_period = new_sample_period;
                next_sample = next_sample.min(t + sample_period);
            }
            if new_tick_period != tick_period {
                tick_period = new_tick_period;
                next_tick = next_tick.min(t + tick_period);
            }

            // Samples go first so a tick at the same instant sees them.
            if t >= next_sample {
                self.sample(t);
                next_sample = skip_ahead(next_sample, sample_period, t);
            }
            if t >= next_tick {
                self.tick(t);
                next_tick = skip_ahead(next_tick, tick_period, t);
            }

            let now = shared.epoch.elapsed().as_secs_f64();
            let wait = (next_sample.min(next_tick) - now).max(0.0);

            thread::sleep(Duration::from_secs_f64(wait).min(MAX_SLEEP));
        }
    }
}

/// The deadline after `due`, moved past `now` when the loop fell behind.
fn skip_ahead(due: f64, period: f64, now: f64) -> f64 {
    let next = due + period;

    if next > now { next } else { now + period }
}

/// Steps the running job with this tick's outputs and applies its result.
fn advance_job(shared: &Shared, inner: &mut Inner, t: f64, outputs: &Outputs) {
    let Some(active) = inner.job.as_mut() else {
        return;
    };

    let kind = active.kind;
    let item = active.item.clone();

    let outcome = match active.job.advance(t, outputs) {
        JobStep::Running(status) => {
            active.status = Some(status);

            return;
        }
        JobStep::Done(result) => {
            // The item as it is now, with the edits made while the job ran.
            let old = inner.calibration.items.get(&item).cloned();
            let calib = active
                .job
                .merge_into(old.clone().unwrap_or_default(), &result.calib);

            // The old calibration is the undo snapshot of exactly this item.
            if let Some(old) = old {
                inner.undo.insert(item.clone(), old);
            }

            if let Some(run) = &result.gaze_run
                && let Err(error) = shared.save_gaze_run(run)
            {
                tracing::warn!("{error}");
            }

            let notes = result.notes.join("; ");
            inner.calibration.items.insert(item.clone(), calib);
            inner.calibration = std::mem::take(&mut inner.calibration).resolve(&shared.layout);

            if let Err(error) = shared.persist(&inner.calibration) {
                tracing::warn!("{error}");
            }

            JobOutcome {
                kind,
                ok: true,
                message: (!notes.is_empty()).then_some(notes),
            }
        }
        JobStep::Failed { message } => JobOutcome {
            kind,
            ok: false,
            message: Some(message),
        },
    };

    inner.job = None;
    inner.recent = Some(RecentResult {
        item,
        outcome,
        until: t + RESULT_HOLD_SEC,
    });
}

/// Builds the snapshot of `item` from this tick's outputs.
fn snapshot_of(
    item: &str,
    outputs: &Outputs,
    inner: &Inner,
    input_source: InputSource,
) -> LiveSnapshot {
    let mut sides: Vec<SideSnapshot> = Vec::new();

    // Outputs of an item are stored side-major in layout order.
    for (key, output) in outputs.item(item) {
        if sides.last().is_none_or(|side| side.side != key.side) {
            sides.push(SideSnapshot {
                side: key.side.clone(),
                axes: Vec::new(),
            });
        }

        if let Some(side) = sides.last_mut() {
            side.axes.push(AxisSnapshot {
                axis: key.axis.clone(),
                output: *output,
            });
        }
    }

    LiveSnapshot {
        item: item.to_owned(),
        sides,
        job: inner.job.as_ref().and_then(|active| active.status.clone()),
        job_result: inner
            .recent
            .as_ref()
            .filter(|recent| recent.item == item)
            .map(|recent| recent.outcome.clone()),
        input_source,
    }
}

/// The job that runs `action`, or `None` when the engine cannot run it yet.
fn job_kind_of(action: &Action) -> Option<JobKind> {
    match action {
        Action::Recenter => Some(JobKind::Recenter),
        Action::AutoCalibrate { method } => Some(match method {
            AutoMethod::LookAround => JobKind::LookAround,
            AutoMethod::Eyelid => JobKind::Eyelid,
            AutoMethod::Expression => JobKind::Expression,
        }),
    }
}

/// A warning when `layout` lacks axes that tracking provides. Their values would
/// be dropped without a word, so a layout override that leaves them out says so.
fn untracked_axes_warning(layout: &Layout) -> Option<String> {
    let missing = tracking::axes::missing_from(layout);
    let first = missing.first()?;

    let warning = format!(
        "{LAYOUT_FILE}: {} tracked axes are missing or have another value range, such as {first}. Tracking can't drive them.",
        missing.len()
    );
    tracing::warn!("{warning}");

    Some(warning)
}

/// Reads the layout override, falling back to the embedded layout with a
/// warning when the file is unusable. A missing file is not a problem.
fn load_layout(dir: &Path) -> (Layout, Option<String>) {
    let path = dir.join(LAYOUT_FILE);

    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (Layout::embedded(), None);
        }
        Err(error) => {
            let warning = format!("{LAYOUT_FILE}: cannot read: {error}");
            tracing::warn!("{warning}, using the embedded layout");

            return (Layout::embedded(), Some(warning));
        }
    };

    match Layout::parse(&text) {
        Ok(layout) => (layout, None),
        Err(error) => {
            let warning = format!("{LAYOUT_FILE}: {error}");
            tracing::warn!("{warning}, using the embedded layout");

            (Layout::embedded(), Some(warning))
        }
    }
}

/// Loads the calibration from `dir`. A missing file gives the defaults; an
/// unreadable or corrupt one is set aside as `calibration.json.corrupt` (so
/// the next save cannot destroy it) and the defaults are used.
fn load_calibration(dir: &Path) -> Calibration {
    let path = dir.join(CALIBRATION_FILE);

    let failure = match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Calibration>(&text) {
            Ok(calibration) => return calibration,
            Err(error) => error.to_string(),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Calibration::default(),
        Err(error) => error.to_string(),
    };

    let mut corrupt = path.clone().into_os_string();
    corrupt.push(CORRUPT_SUFFIX);
    let corrupt = PathBuf::from(corrupt);

    // An older .corrupt file is overwritten; remove first so the rename works
    // on every platform.
    let _ = fs::remove_file(&corrupt);
    match fs::rename(&path, &corrupt) {
        Ok(()) => tracing::warn!(
            path = %path.display(),
            error = %failure,
            "calibration corrupt, moved aside, using defaults"
        ),
        Err(error) => tracing::warn!(
            path = %path.display(),
            error = %failure,
            %error,
            "calibration unusable and cannot be moved aside, using defaults"
        ),
    }

    Calibration::default()
}

/// Writes the calibration atomically: temporary file, then rename, so a crash
/// never leaves a half-written file.
/// Writes `run` to `dir` as `run-<ms>.json`, with the run's start time, or now when
/// it has none. A name already taken gets a number.
fn save_gaze_run(dir: &Path, run: &calib::GazeRun) -> io::Result<()> {
    let ms = run.context.started_unix_ms.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64)
    });
    let text = serde_json::to_string_pretty(run).map_err(io::Error::other)?;

    fs::create_dir_all(dir)?;

    for number in 0.. {
        let name = match number {
            0 => format!("run-{ms}.json"),
            _ => format!("run-{ms}-{number}.json"),
        };

        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(name))
        {
            Ok(mut file) => return io::Write::write_all(&mut file, text.as_bytes()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }

    unreachable!("some number is free")
}

fn save_calibration(dir: &Path, calibration: &Calibration) -> io::Result<()> {
    let path = dir.join(CALIBRATION_FILE);
    let text = serde_json::to_string_pretty(calibration).map_err(io::Error::other)?;

    fs::create_dir_all(dir)?;

    let mut temp = path.clone().into_os_string();
    temp.push(TEMP_SUFFIX);
    let temp = PathBuf::from(temp);

    let written = fs::write(&temp, text).and_then(|()| fs::rename(&temp, &path));
    if written.is_err() {
        // Do not leave the temporary file behind.
        let _ = fs::remove_file(&temp);
    }

    written
}
