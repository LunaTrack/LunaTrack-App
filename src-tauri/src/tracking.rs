//! Connects the tracking crate to the app: frames in, camera views, the model
//! store, and thread lifetime.
//!
//! Every method that touches the store or reads a file blocks, so the commands run
//! them on a blocking thread.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use calib::Outputs;
use client::FrameTap;
use codec::FRAME_PIXELS;
use serde::Serialize;
use tracking::adapter::{self, Availability, ModelKind, TrackingSlot};
use tracking::frames::CameraRole;
use tracking::osc::{OscSender, OutputSettings, OutputStatus};
use tracking::preprocess::View;
use tracking::runtime::Provider;
use tracking::service::Tracker;
use tracking::source::TrackingSource;
use tracking::stats::SlotStats;
use tracking::store::{
    ModelEntry, ModelStore, Processor, SlotSettings, TrackingSettings, read_model_file,
};
use tracking::worker::{Flips, LoadRequest, SlotState};

use crate::calibration::{CalibrationService, OutputSink};
use crate::settings::CameraView;
use crate::state::lock;

// Both crates name this size, so a change in one must not go unnoticed.
const _: () = assert!(FRAME_PIXELS == tracking::frames::FRAME_PIXELS);

/// How long each worker gets to end when the app exits.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// What the UI shows when the app has no state folder to keep the models' settings in.
const UNUSABLE: &str =
    "Tracking isn't available because the app couldn't open its settings folder.";

/// How a camera view reads for a model: models are gray, so the pad color becomes
/// the same gray the Tracking page's canvas would give it.
pub fn view_of(view: &CameraView) -> View {
    View {
        rotation_deg: view.rotation_deg,
        zoom_percent: view.zoom_percent,
        pad_luma: pad_luma(&view.pad_color),
    }
}

/// The luma of a `#rrggbb` color, with the Rec. 601 weights. Settings normalize the
/// color, so anything else reads as black.
fn pad_luma(color: &str) -> u8 {
    let channel = |range| {
        color
            .get(range)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            .map_or(0.0, f32::from)
    };

    (0.299 * channel(1..3) + 0.587 * channel(3..5) + 0.114 * channel(5..7) + 0.5) as u8
}

/// What a slot shows of its state. Serializes as `off`, `loading`, `running` or `failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SlotRunState {
    Off,
    Loading,
    Running,
    Failed,
}

/// One slot as the UI shows it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotView {
    pub model_id: Option<String>,
    pub processor: Processor,
    pub cpu_threads: u32,
    pub state: SlotRunState,

    /// Set while the state is `failed`.
    pub error: Option<String>,

    /// Where the model really runs, set only while it is running.
    pub provider: Option<Provider>,

    /// Why the GPU isn't used although it was asked for.
    pub gpu_error: Option<String>,
}

/// Whether one registry axis can get values, and from which axis of the table.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisAvailabilityView {
    pub item: &'static str,
    pub side: &'static str,
    pub axis: &'static str,
    pub availability: Availability,
}

/// The latest calibration swap between model types. The UI reloads the calibration
/// when `count` changes. Not saved: it only says what happened since the app started.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationSwapView {
    /// How many switches since the app started.
    pub count: u64,

    /// The slot of the newest switch.
    pub slot: Option<TrackingSlot>,

    /// Whether the newest switch brought back a saved calibration, rather than defaults.
    pub restored: bool,
}

/// Everything the Tracking page shows about models.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackingStateView {
    /// False when the app has no state folder, so nothing can be imported.
    pub usable: bool,
    pub models: Vec<ModelEntry>,
    pub eye: SlotView,
    pub face: SlotView,
    pub flips: Flips,

    /// One row per axis of the registry.
    pub axes: Vec<AxisAvailabilityView>,

    /// The latest calibration swap.
    pub calibration_swap: CalibrationSwapView,

    /// Where calibrated values are sent over OSC, and whether they are.
    pub output: OutputSettings,

    /// What the OSC output is doing.
    pub output_status: OutputStatus,

    /// True when this run cleared the NEXT eyelid calibration, because NEXT lids now
    /// count a squeeze. The UI asks the user to calibrate the eyelids again.
    pub eyelid_reset: bool,

    /// True while the MJPEG bridge has stopped the models and the OSC output.
    pub paused: bool,
}

/// Timings of both slots.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackingStatsView {
    pub eye: SlotStats,
    pub face: SlotStats,
}

/// What the service and its loading thread share.
struct Shared {
    tracker: Arc<Tracker>,

    /// `None` until `start` opens it, and for good when the app has no state folder.
    store: Mutex<Option<ModelStore>>,

    /// Not saved; see [`CalibrationSwapView`].
    swap: Mutex<CalibrationSwapView>,

    /// Sends calibrated values over OSC. Its thread runs only once `start` spawns it.
    output: OscSender,

    /// Set by `start` when it cleared the NEXT eyelid calibration; not saved.
    eyelid_reset: AtomicBool,

    /// Set while the MJPEG bridge feeds another app: no model runs and nothing is
    /// sent over OSC, but the selections and settings stay. Not saved.
    paused: AtomicBool,
}

/// Owns the tracker and the model store for the app's lifetime.
pub struct TrackingService {
    shared: Arc<Shared>,

    /// Where `tracking.json` lives. Empty when the app failed to start.
    state_dir: PathBuf,
}

impl TrackingService {
    /// Builds the service with no threads running yet and no store open.
    pub fn new(views: &[CameraView; 3], state_dir: &Path) -> Self {
        let service = Self {
            shared: Arc::new(Shared {
                tracker: Arc::default(),
                store: Mutex::new(None),
                swap: Mutex::default(),
                output: OscSender::new(),
                eyelid_reset: AtomicBool::new(false),
                paused: AtomicBool::new(false),
            }),
            state_dir: state_dir.to_path_buf(),
        };
        service.set_views(views);

        service
    }

    /// What the client's decode threads call for each frame. Frames are copied only
    /// while a model needs them.
    pub fn tap(&self) -> FrameTap {
        let tracker = Arc::clone(&self.shared.tracker);

        Arc::new(move |frame| tracker.publish_frame(frame.stream, &frame.pixels))
    }

    /// Starts the threads, opens the stored settings in `models_dir`, and loads the
    /// selected models. Does nothing without a state folder: the service then stays
    /// unusable.
    ///
    /// `calibration` is the one the eye items live in, which the one-time NEXT eyelid
    /// clearing may reset.
    pub fn start(&self, models_dir: PathBuf, calibration: &CalibrationService) {
        if self.state_dir.as_os_str().is_empty() {
            return;
        }

        if let Err(error) = self.shared.tracker.spawn() {
            tracing::error!("cannot start the tracking threads: {error}");
            return;
        }

        let mut store = ModelStore::load(&self.state_dir, &models_dir);
        adopt_selected_kinds(&mut store);

        let cleared = clear_next_eyelid(&mut store, calibration);
        self.shared.eyelid_reset.store(cleared, Ordering::Relaxed);

        self.shared.tracker.set_flips(store.settings().flips);

        if let Err(error) = self.shared.output.spawn() {
            tracing::error!("cannot start the OSC output thread: {error}");
        }
        self.shared
            .configure_output(store.settings().output.clone());
        *lock(&self.shared.store) = Some(store);

        // Reading and opening the models can take seconds, so setup doesn't wait for them.
        let shared = Arc::clone(&self.shared);
        let loader = thread::Builder::new()
            .name("tracking-models".to_owned())
            .spawn(move || load_selected(&shared));

        if let Err(error) = loader {
            tracing::error!("cannot start the model loader: {error}");
        }
    }

    /// Applies the camera views. Tile zoom and rotation change what models read.
    pub fn set_views(&self, views: &[CameraView; 3]) {
        for (role, view) in CameraRole::ALL.into_iter().zip(views) {
            self.shared.tracker.set_view(role, view_of(view));
        }
    }

    /// The source for the calibration engine, on the clock that starts at `zero`.
    pub fn source(&self, zero: Instant) -> TrackingSource {
        self.shared.tracker.source(zero)
    }

    /// What the Tracking page shows. Without a store, `usable` is false and every
    /// slot is off.
    pub fn state(&self) -> TrackingStateView {
        let store = lock(&self.shared.store);

        self.view_of(store.as_ref())
    }

    /// Timings of both slots.
    pub fn stats(&self) -> TrackingStatsView {
        TrackingStatsView {
            eye: self.shared.tracker.stats(TrackingSlot::Eye),
            face: self.shared.tracker.stats(TrackingSlot::Face),
        }
    }

    /// Stores a model file the user picked. It is selected when its slot is empty,
    /// and then the slot's calibration follows its type.
    pub fn import(
        &self,
        path: &Path,
        kind: ModelKind,
        calibration: &CalibrationService,
    ) -> Result<TrackingStateView, String> {
        if lock(&self.shared.store).is_none() {
            return Err(UNUSABLE.to_owned());
        }

        // Checking the file can take seconds, so the store stays free meanwhile.
        let bytes = read_model_file(path, kind).map_err(|error| error.to_string())?;
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("model.onnx");

        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;
        let entry = store
            .add(&bytes, kind, file_name)
            .map_err(|error| error.to_string())?;

        if store
            .selected(kind.slot())
            .is_some_and(|selected| selected.id == entry.id)
        {
            apply(&self.shared, store, kind.slot());
            self.switch(store, kind.slot(), calibration)?;
        }

        Ok(self.view_of(Some(&*store)))
    }

    /// Forgets a model. A slot that ran it is emptied.
    pub fn remove(&self, id: &str) -> Result<TrackingStateView, String> {
        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        let selected_in = [TrackingSlot::Eye, TrackingSlot::Face]
            .into_iter()
            .find(|slot| store.slot_settings(*slot).model_id.as_deref() == Some(id));

        store.remove(id).map_err(|error| error.to_string())?;

        if let Some(slot) = selected_in {
            apply(&self.shared, store, slot);
        }

        Ok(self.view_of(Some(&*store)))
    }

    /// Chooses the model of a slot, or none with `None`. The slot's calibration
    /// follows the type of the new model.
    pub fn select(
        &self,
        slot: TrackingSlot,
        id: Option<&str>,
        calibration: &CalibrationService,
    ) -> Result<TrackingStateView, String> {
        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        let before = store.slot_settings(slot).model_id.clone();
        store.select(slot, id).map_err(|error| error.to_string())?;

        if store.slot_settings(slot).model_id != before {
            apply(&self.shared, store, slot);
            self.switch(store, slot, calibration)?;
        }

        Ok(self.view_of(Some(&*store)))
    }

    /// Sets how a slot runs, and reloads its model when something changed.
    pub fn set_options(
        &self,
        slot: TrackingSlot,
        processor: Processor,
        cpu_threads: u32,
    ) -> Result<TrackingStateView, String> {
        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        let before = store.slot_settings(slot).clone();
        store
            .set_options(slot, processor, cpu_threads)
            .map_err(|error| error.to_string())?;

        let after = store.slot_settings(slot).clone();
        if after != before && after.model_id.is_some() {
            apply(&self.shared, store, slot);
        }

        Ok(self.view_of(Some(&*store)))
    }

    /// Sets which gaze directions to turn around. This applies from the next run.
    pub fn set_flips(&self, flips: Flips) -> Result<TrackingStateView, String> {
        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        store.set_flips(flips).map_err(|error| error.to_string())?;
        self.shared.tracker.set_flips(flips);

        Ok(self.view_of(Some(&*store)))
    }

    /// Checks, stores and applies the OSC output settings. Invalid settings change
    /// nothing.
    pub fn set_output(&self, output: OutputSettings) -> Result<TrackingStateView, String> {
        let output = output.normalized()?;

        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        store
            .set_output(output.clone())
            .map_err(|error| error.to_string())?;
        self.shared.configure_output(output);

        Ok(self.view_of(Some(&*store)))
    }

    /// Stops or resumes the models and the OSC output, for the MJPEG bridge. The
    /// selections stay, so resuming loads the same models again.
    pub fn set_paused(&self, paused: bool) {
        // Under the store's lock, so a selection made meanwhile sees the new flag.
        let guard = lock(&self.shared.store);
        if self.shared.paused.swap(paused, Ordering::AcqRel) == paused {
            return;
        }

        if let Some(store) = guard.as_ref() {
            apply(&self.shared, store, TrackingSlot::Eye);
            apply(&self.shared, store, TrackingSlot::Face);
            self.shared
                .configure_output(store.settings().output.clone());
        }
    }

    /// Where each engine tick's outputs go. The engine calls it under its own lock,
    /// which is why the sender's publish does no socket work.
    pub fn output_sink(&self) -> OutputSink {
        let shared = Arc::clone(&self.shared);

        Arc::new(move |outputs: &Outputs| shared.output.publish(outputs))
    }

    /// The state as the UI shows it, with the latest calibration swap.
    fn view_of(&self, store: Option<&ModelStore>) -> TrackingStateView {
        let swap = lock(&self.shared.swap).clone();

        view(
            store,
            &self.shared.tracker,
            swap,
            self.shared.output.status(),
            self.shared.eyelid_reset.load(Ordering::Relaxed),
            self.shared.paused.load(Ordering::Acquire),
        )
    }

    /// Switches a slot's calibration to its selected model's type, and counts a
    /// switch for the UI. Called after the slot has been applied, so the old
    /// model's results are already dropped.
    fn switch(
        &self,
        store: &mut ModelStore,
        slot: TrackingSlot,
        calibration: &CalibrationService,
    ) -> Result<(), String> {
        if let Some(restored) = switch_calibration(store, slot, calibration)? {
            let mut swap = lock(&self.shared.swap);

            swap.count += 1;
            swap.slot = Some(slot);
            swap.restored = restored;
        }

        Ok(())
    }

    /// Ends the threads and frees the sessions, then stops the OSC output.
    pub fn shutdown(&self) {
        if !self.shared.tracker.shutdown(SHUTDOWN_TIMEOUT) {
            tracing::warn!("a tracking thread did not end in time");
        }

        if !self.shared.output.stop(SHUTDOWN_TIMEOUT) {
            tracing::warn!("the OSC output thread did not end in time");
        }
    }
}

impl Shared {
    /// Gives the OSC sender the stored settings, switched off while paused.
    fn configure_output(&self, mut output: OutputSettings) {
        if self.paused.load(Ordering::Acquire) {
            output.enabled = false;
        }

        self.output.configure(output);
    }
}

/// Makes a slot run what the store selects for it, or nothing while paused.
fn apply(shared: &Shared, store: &ModelStore, slot: TrackingSlot) {
    if shared.paused.load(Ordering::Acquire) {
        shared.tracker.unload(slot);
        return;
    }

    apply_slot(&shared.tracker, store, slot);
}

/// The store, or the message for a service without one.
fn usable(store: &mut Option<ModelStore>) -> Result<&mut ModelStore, String> {
    store.as_mut().ok_or_else(|| UNUSABLE.to_owned())
}

/// Loads both slots' selected models, once, at startup.
fn load_selected(shared: &Shared) {
    let guard = lock(&shared.store);

    if let Some(store) = guard.as_ref() {
        apply(shared, store, TrackingSlot::Eye);
        apply(shared, store, TrackingSlot::Face);
    }
}

/// Gives every slot that has a model but no known calibration type the model's
/// type. The calibration it has then belongs to that type, as it would for any
/// first model.
fn adopt_selected_kinds(store: &mut ModelStore) {
    for slot in [TrackingSlot::Eye, TrackingSlot::Face] {
        let Some(kind) = store.selected(slot).map(|entry| entry.kind) else {
            continue;
        };

        if store.calibrated(slot).is_some() {
            continue;
        }

        if let Err(error) = store.adopt_calibration(slot, kind) {
            tracing::warn!("cannot record the calibration type of the {slot:?} slot: {error}");
        }
    }
}

/// Clears the NEXT eyelid calibration once, after the squeeze change. Saved NEXT
/// eyelid values were made on the old scale, which a squint didn't reach, so they no
/// longer fit. The saved eyelid is dropped in any case, and the live one is reset
/// when NEXT is the calibrated type. Runs once: the store records it.
///
/// Returns whether a calibration was cleared in this run.
fn clear_next_eyelid(store: &mut ModelStore, calibration: &CalibrationService) -> bool {
    if store.settings().next_lid_squeeze {
        return false;
    }

    let live = store.calibrated(TrackingSlot::Eye) == Some(ModelKind::EtvrNext);
    let saved = store
        .stashed(ModelKind::EtvrNext)
        .is_some_and(|items| items.contains_key("eyelid"));

    if live {
        // A failed reset leaves the flag unset, so the next start tries again.
        if let Err(error) = calibration.swap_items(&["eyelid"], &BTreeMap::new()) {
            tracing::warn!("cannot clear the NEXT eyelid calibration: {error}");

            return false;
        }
    }

    if let Err(error) = store.finish_next_lid_squeeze() {
        tracing::warn!("cannot record the NEXT eyelid clearing: {error}");
    }

    live || saved
}

/// Makes a slot's calibration match the type of its selected model. A slot's first
/// model keeps the calibration as it is; a switch between types swaps the slot's
/// items with the saved calibration of the new type, or with defaults when there is
/// none. The old type's calibration is saved for its next return.
///
/// Returns `Some(restored)` when the calibration was swapped, where `restored` says a
/// saved calibration came back. On failure the model stays selected.
fn switch_calibration(
    store: &mut ModelStore,
    slot: TrackingSlot,
    calibration: &CalibrationService,
) -> Result<Option<bool>, String> {
    // An empty slot keeps its calibration; the next model's type decides.
    let Some(kind) = store.selected(slot).map(|entry| entry.kind) else {
        return Ok(None);
    };

    let Some(from) = store.calibrated(slot) else {
        // The first model takes over whatever the calibration is now.
        store
            .adopt_calibration(slot, kind)
            .map_err(|error| error.to_string())?;

        return Ok(None);
    };

    if from == kind {
        return Ok(None);
    }

    let restored = store.stashed(kind).is_some();
    let restore = store.stashed(kind).cloned().unwrap_or_default();
    let items = adapter::items_of_slot(slot);

    let current = calibration.swap_items(&items, &restore)?;
    if let Err(error) = store.finish_switch(slot, from, current.clone(), kind) {
        // The stash would be the only other copy of these values, so they go back.
        let _ = calibration.swap_items(&items, &current);

        return Err(error.to_string());
    }

    Ok(Some(restored))
}

/// Makes a slot run what the store selects for it. The caller holds the store's lock,
/// so two changes to one slot reach the tracker in the order they were made.
fn apply_slot(tracker: &Tracker, store: &ModelStore, slot: TrackingSlot) {
    let Some(entry) = store.selected(slot) else {
        tracker.unload(slot);
        return;
    };

    match store.read_selected(slot) {
        Some(Ok(bytes)) => {
            let settings = store.slot_settings(slot);

            tracker.load(LoadRequest {
                kind: entry.kind,
                bytes: Arc::from(bytes),
                provider: settings.processor.provider(),
                cpu_threads: usize::try_from(settings.cpu_threads).unwrap_or(1),
            });
        }
        Some(Err(error)) => tracker.report_failure(slot, entry.kind, error.to_string()),
        None => tracker.unload(slot),
    }
}

/// The state as the UI shows it. Without a store, nothing is usable and every slot is off.
fn view(
    store: Option<&ModelStore>,
    tracker: &Tracker,
    calibration_swap: CalibrationSwapView,
    output_status: OutputStatus,
    eyelid_reset: bool,
    paused: bool,
) -> TrackingStateView {
    let defaults = TrackingSettings::default();
    let settings = store.map_or(&defaults, ModelStore::settings);

    let eye = slot_view(store, tracker, TrackingSlot::Eye);
    let face = slot_view(store, tracker, TrackingSlot::Face);

    let axes = adapter::axis_availability(
        running_model(store, tracker, TrackingSlot::Eye),
        running_model(store, tracker, TrackingSlot::Face),
    )
    .into_iter()
    .map(|(def, availability)| AxisAvailabilityView {
        item: def.item,
        side: def.side,
        axis: def.axis,
        availability,
    })
    .collect();

    TrackingStateView {
        usable: store.is_some(),
        models: settings.models.clone(),
        eye,
        face,
        flips: settings.flips,
        axes,
        calibration_swap,
        output: settings.output.clone(),
        output_status,
        eyelid_reset,
        paused,
    }
}

/// One slot's view. A slot without a model is off, whatever an earlier model left.
fn slot_view(store: Option<&ModelStore>, tracker: &Tracker, slot: TrackingSlot) -> SlotView {
    let settings = store.map_or_else(SlotSettings::default, |store| {
        store.slot_settings(slot).clone()
    });

    let mut view = SlotView {
        model_id: settings.model_id.clone(),
        processor: settings.processor,
        cpu_threads: settings.cpu_threads,
        state: SlotRunState::Off,
        error: None,
        provider: None,
        gpu_error: None,
    };

    if store.and_then(|store| store.selected(slot)).is_none() {
        return view;
    }

    let status = tracker.status(slot);
    view.state = match &status.state {
        SlotState::Off => SlotRunState::Off,
        SlotState::Loading => SlotRunState::Loading,
        SlotState::Running => SlotRunState::Running,
        SlotState::Failed(message) => {
            view.error = Some(message.clone());

            SlotRunState::Failed
        }
    };

    if status.state == SlotState::Running {
        view.provider = status.provider;
    }
    view.gpu_error = status.gpu_error;

    view
}

/// The selected model's type, and whether its slot runs, for the axis table.
fn running_model(
    store: Option<&ModelStore>,
    tracker: &Tracker,
    slot: TrackingSlot,
) -> Option<(ModelKind, bool)> {
    let entry = store?.selected(slot)?;

    Some((entry.kind, tracker.status(slot).state == SlotState::Running))
}
