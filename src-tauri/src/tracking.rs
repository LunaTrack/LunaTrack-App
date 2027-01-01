//! Connects the tracking crate to the app: frames in, camera crops, the model
//! store, and thread lifetime.
//!
//! Every method that touches the store or reads a file blocks, so the commands run
//! them on a blocking thread.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use calib::Outputs;
use client::FrameTap;
use codec::FRAME_PIXELS;
use serde::Serialize;
use tauri::ipc::Channel;
use tracking::adapter::{self, Availability, ModelKind, TrackingSlot};
use tracking::frames::CameraRole;
use tracking::osc::{Claims, OscSender, OutputSettings, OutputStatus};
use tracking::player::{ReplaySink, ReplayStatus};
use tracking::preprocess::Crop;
use tracking::recorder::RecorderStatus;
use tracking::recording::EXTENSION;
use tracking::runtime::Provider;
use tracking::service::{RecordRequest, Tracker};
use tracking::source::TrackingSource;
use tracking::stats::SlotStats;
use tracking::store::{
    ModelEntry, ModelStore, Processor, SlotSettings, TrackingSettings, check_model, read_model_file,
};
use tracking::worker::{Landmarks, LoadRequest, SlotState};

use crate::calibration::{CalibrationService, OutputSink};
use crate::leap_release::LeapReleases;
use crate::settings::CameraCrop;
use crate::state::lock;

// Both crates name this size, so a change in one must not go unnoticed.
const _: () = assert!(FRAME_PIXELS == tracking::frames::FRAME_PIXELS);

/// How long each worker gets to end when the app exits.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// How often the landmark thread looks for new points: the previews draw at most 30
/// frames a second.
const LANDMARK_INTERVAL: Duration = Duration::from_millis(33);

/// The longest recording, in seconds. Both eyes at full rate write about 6 MB a second.
pub const MAX_RECORDING_SECONDS: u32 = 600;

/// What the UI shows when the app has no state folder to keep the models' settings in.
const UNUSABLE: &str =
    "Tracking isn't available because the app couldn't open its settings folder.";

/// How a camera crop reads for a model: the same rectangle the Tracking page shows.
pub fn crop_of(crop: &CameraCrop) -> Crop {
    Crop {
        center_x: crop.center_x,
        center_y: crop.center_y,
        width: crop.width,
        height: crop.height,
        angle_deg: crop.angle_deg,
    }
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

    /// The user paused tracking: the models stay loaded but don't run. A slot's state
    /// says nothing about it.
    pub paused: bool,
    pub models: Vec<ModelEntry>,
    pub eye: SlotView,
    pub face: SlotView,

    /// The second face model that reads one-sided cheek puffs, if one is chosen.
    pub cheek_model_id: Option<String>,

    /// Why the cheek puff model isn't in use although one is chosen.
    pub cheek_error: Option<String>,

    /// One row per axis of the registry.
    pub axes: Vec<AxisAvailabilityView>,

    /// The latest calibration swap.
    pub calibration_swap: CalibrationSwapView,

    /// Where calibrated values are sent over OSC, and whether they are.
    pub output: OutputSettings,

    /// What the OSC output is doing.
    pub output_status: OutputStatus,

    /// True when this run cleared the eyelid calibration, because the NEXT or the LEAP
    /// lid is now measured differently. The UI asks the user to calibrate the eyelids
    /// again.
    pub eyelid_reset: bool,

    /// True when this run cleared the LEAP gaze calibration for the sign change. The
    /// UI asks the user to set the camera flips and calibrate gaze again.
    pub gaze_reset: bool,
}

/// A camera's landmarks changed: new points, or `None` once there are none to show.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LandmarksView {
    /// Camera 0 to 2.
    pub camera: u8,

    /// The points as (x, y) on 0..1 of the crop the model read, x right and y down.
    pub points: Option<Vec<[f32; 2]>>,

    /// The quality gate dropped the gaze of the frame the points came from.
    pub refused: bool,
}

/// What changed since `last`, the sequence numbers already sent per camera, which
/// this updates.
pub fn landmark_changes(
    last: &mut [Option<u64>; 3],
    current: [Option<Landmarks>; 3],
) -> Vec<LandmarksView> {
    let mut changes = Vec::new();

    for (camera, (sent, found)) in last.iter_mut().zip(current).enumerate() {
        let seq = found.map(|found| found.seq);
        if seq == *sent {
            continue;
        }

        *sent = seq;
        changes.push(LandmarksView {
            camera: camera as u8,
            points: found.map(|found| found.points.to_vec()),
            refused: found.is_some_and(|found| found.refused),
        });
    }

    changes
}

/// The last recording and the last replay, running or ended, and where recordings go.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStateView {
    pub recording: Option<RecorderStatus>,
    pub replay: Option<ReplayStatus>,

    /// Where new recordings are saved; empty without a state folder.
    pub folder: PathBuf,
}

/// A file name of letters, digits, `-` and `_` only, so the name the page gives can't
/// reach outside the recordings folder.
fn safe_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();

    if kept.is_empty() {
        "recording".to_owned()
    } else {
        kept
    }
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

    /// Set by `start` when it cleared the LEAP gaze calibration; not saved.
    gaze_reset: AtomicBool,
}

/// Owns the tracker and the model store for the app's lifetime.
pub struct TrackingService {
    shared: Arc<Shared>,

    /// Where `tracking.json` lives. Empty when the app failed to start.
    state_dir: PathBuf,

    /// Bumped by every landmark subscription and unsubscription; a landmark thread
    /// ends once it no longer holds the current value.
    landmark_subscription: Arc<AtomicU64>,
}

impl TrackingService {
    /// Builds the service with no threads running yet and no store open.
    pub fn new(crops: &[CameraCrop; 3], state_dir: &Path) -> Self {
        let service = Self {
            shared: Arc::new(Shared {
                tracker: Arc::default(),
                store: Mutex::new(None),
                swap: Mutex::default(),
                output: OscSender::new(),
                eyelid_reset: AtomicBool::new(false),
                gaze_reset: AtomicBool::new(false),
            }),
            state_dir: state_dir.to_path_buf(),
            landmark_subscription: Arc::default(),
        };
        service.set_crops(crops);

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
    /// and LEAP gaze clearings may reset.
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

        let next = clear_next_eyelid(&mut store, calibration);
        let leap = clear_leap_eyelid(&mut store, calibration);
        self.shared
            .eyelid_reset
            .store(next || leap, Ordering::Relaxed);

        let cleared = clear_leap_gaze(&mut store, calibration);
        self.shared.gaze_reset.store(cleared, Ordering::Relaxed);

        if let Err(error) = self.shared.output.spawn() {
            tracing::error!("cannot start the OSC output thread: {error}");
        }
        self.shared
            .output
            .configure(store.settings().output.clone());
        self.shared.output.set_claims(claims_of(&store));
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

    /// Where recordings are saved; empty without a state folder.
    pub fn recordings_dir(&self) -> PathBuf {
        if self.state_dir.as_os_str().is_empty() {
            PathBuf::new()
        } else {
            self.state_dir.join("recordings")
        }
    }

    /// The last recording and replay.
    pub fn recording_state(&self) -> RecordingStateView {
        RecordingStateView {
            recording: self.shared.tracker.recording_status(),
            replay: self.shared.tracker.replay_status(),
            folder: self.recordings_dir(),
        }
    }

    /// Starts recording `cameras` to a new file named after `name` in the recordings
    /// folder, for at most `max_seconds`. `sensor` is the device's camera settings, kept
    /// in the file's header.
    pub fn start_recording(
        &self,
        name: &str,
        cameras: Vec<u8>,
        max_seconds: u32,
        sensor: serde_json::Value,
    ) -> Result<RecordingStateView, String> {
        let folder = self.recordings_dir();
        if folder.as_os_str().is_empty() {
            return Err(UNUSABLE.to_owned());
        }
        if cameras.is_empty() || cameras.iter().any(|camera| *camera > 2) {
            return Err("choose at least one camera to record".to_owned());
        }

        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;

        // An existing file is never overwritten: the name gets a number instead.
        let stem = safe_name(name);
        let mut path = folder.join(format!("{stem}.{EXTENSION}"));
        let mut number = 2;
        while path.exists() {
            path = folder.join(format!("{stem}-{number}.{EXTENSION}"));
            number += 1;
        }

        let started_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            });

        let request = RecordRequest {
            cameras,
            max: Duration::from_secs(u64::from(max_seconds.clamp(1, MAX_RECORDING_SECONDS))),
            started_unix_ms,
            sensor,
        };

        self.shared
            .tracker
            .start_recording(&path, request)
            .map_err(|error| error.to_string())?;

        Ok(self.recording_state())
    }

    /// Ends the recording.
    pub fn stop_recording(&self) -> RecordingStateView {
        self.shared.tracker.stop_recording();

        self.recording_state()
    }

    /// Plays `path` to the models in place of the live frames; `preview` gets them too.
    pub fn start_replay(
        &self,
        path: &Path,
        looping: bool,
        preview: ReplaySink,
    ) -> Result<RecordingStateView, String> {
        self.shared
            .tracker
            .start_replay(path, looping, preview)
            .map_err(|error| error.to_string())?;

        Ok(self.recording_state())
    }

    /// Ends the replay; live frames reach the models again.
    pub fn stop_replay(&self) -> RecordingStateView {
        self.shared.tracker.stop_replay();

        self.recording_state()
    }

    /// Set while a replay feeds the models.
    pub fn replaying_flag(&self) -> Arc<AtomicBool> {
        self.shared.tracker.replaying_flag()
    }

    /// Applies the camera crops. The crop changes what models read.
    pub fn set_crops(&self, crops: &[CameraCrop; 3]) {
        for (role, crop) in CameraRole::ALL.into_iter().zip(crops) {
            self.shared.tracker.set_crop(role, crop_of(crop));
        }
    }

    /// Pauses the models, or runs them again. Not saved, so the app always starts with
    /// tracking on.
    pub fn set_paused(&self, paused: bool) -> TrackingStateView {
        self.shared.tracker.set_paused(paused);

        self.state()
    }

    /// The source for the calibration engine, on the clock that starts at `zero`.
    pub fn source(&self, zero: Instant) -> TrackingSource {
        self.shared.tracker.source(zero)
    }

    /// Sends each camera's landmarks to `channel` as they change, at most every
    /// [`LANDMARK_INTERVAL`]. A second call replaces the first subscriber. The thread
    /// runs only while someone is subscribed.
    pub fn subscribe_landmarks(&self, channel: Channel<Vec<LandmarksView>>) {
        let subscription = Arc::clone(&self.landmark_subscription);
        let mine = subscription.fetch_add(1, Ordering::AcqRel) + 1;
        let tracker = Arc::clone(&self.shared.tracker);

        let spawned = thread::Builder::new()
            .name("tracking-landmarks".to_owned())
            .spawn(move || {
                let mut last = [None; 3];

                while subscription.load(Ordering::Acquire) == mine {
                    let now = Instant::now();
                    let current = CameraRole::ALL.map(|role| tracker.landmarks(role, now));
                    let changes = landmark_changes(&mut last, current);

                    // A failed send means the webview went away; it subscribes again when it is back.
                    if !changes.is_empty() && channel.send(changes).is_err() {
                        break;
                    }

                    thread::sleep(LANDMARK_INTERVAL);
                }
            });

        if let Err(error) = spawned {
            tracing::error!("cannot start the landmark thread: {error}");
        }
    }

    /// Stops sending landmarks. Succeeds when nobody is subscribed.
    pub fn unsubscribe_landmarks(&self) {
        self.landmark_subscription.fetch_add(1, Ordering::AcqRel);
    }

    /// What the Tracking page shows. Without a store, `usable` is false and every
    /// slot is off.
    pub fn state(&self) -> TrackingStateView {
        let store = lock(&self.shared.store);

        self.view_of(store.as_ref())
    }

    /// The model the eye calibration was made with, when a store is open.
    pub fn eye_model(&self) -> Option<ModelKind> {
        lock(&self.shared.store)
            .as_ref()
            .and_then(|store| store.calibrated(TrackingSlot::Eye))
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
        let model = read_model_file(path, kind).map_err(|error| error.to_string())?;
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("model.onnx");

        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;
        let entry = store
            .add(&model, kind, file_name)
            .map_err(|error| error.to_string())?;

        if store
            .selected(kind.slot())
            .is_some_and(|selected| selected.id == entry.id)
        {
            apply_slot(&self.shared.tracker, store, kind.slot());
            self.shared.output.set_claims(claims_of(store));
            self.switch(store, kind.slot(), calibration)?;
        }

        Ok(self.view_of(Some(&*store)))
    }

    /// Downloads the newest LunaTrack-LEAP and makes it the eye model. A version that is
    /// already stored is only selected.
    pub fn download_leap(
        &self,
        releases: &LeapReleases,
        calibration: &CalibrationService,
    ) -> Result<TrackingStateView, String> {
        if lock(&self.shared.store).is_none() {
            return Err(UNUSABLE.to_owned());
        }

        // The store stays free while the network and the check take their time.
        let release = releases.latest().map_err(|error| error.to_string())?;

        let stored = usable(&mut lock(&self.shared.store))?
            .settings()
            .models
            .iter()
            .find(|entry| entry.version.as_ref() == Some(&release.version))
            .map(|entry| entry.id.clone());

        if let Some(id) = stored {
            return self.select(TrackingSlot::Eye, Some(&id), calibration);
        }

        let bytes = releases
            .download(&release)
            .map_err(|error| error.to_string())?;
        let model = check_model(bytes, ModelKind::EtvrLeap).map_err(|error| error.to_string())?;

        // With another version inside, the app would offer the same release again and again.
        if model.version.as_ref() != Some(&release.version) {
            return Err(format!(
                "the file of release {} has another version inside",
                release.version
            ));
        }

        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        let entry = store
            .add(&model, ModelKind::EtvrLeap, &release.file_name)
            .map_err(|error| error.to_string())?;
        store
            .select(TrackingSlot::Eye, Some(&entry.id))
            .map_err(|error| error.to_string())?;

        apply_slot(&self.shared.tracker, store, TrackingSlot::Eye);
        self.shared.output.set_claims(claims_of(store));
        self.switch(store, TrackingSlot::Eye, calibration)?;

        Ok(self.view_of(Some(&*store)))
    }

    /// Forgets a model. A slot that ran it is emptied, and the face slot goes on without
    /// it if it was the cheek puff model.
    pub fn remove(&self, id: &str) -> Result<TrackingStateView, String> {
        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        let used_in = [TrackingSlot::Eye, TrackingSlot::Face]
            .into_iter()
            .find(|slot| store.slot_settings(*slot).model_id.as_deref() == Some(id))
            .or_else(|| {
                (store.settings().cheek_model_id.as_deref() == Some(id))
                    .then_some(TrackingSlot::Face)
            });

        store.remove(id).map_err(|error| error.to_string())?;

        if let Some(slot) = used_in {
            apply_slot(&self.shared.tracker, store, slot);
            self.shared.output.set_claims(claims_of(store));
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
            apply_slot(&self.shared.tracker, store, slot);
            self.shared.output.set_claims(claims_of(store));
            self.switch(store, slot, calibration)?;
        }

        Ok(self.view_of(Some(&*store)))
    }

    /// Chooses the face model that reads one-sided cheek puffs, or none with `None`,
    /// and reloads the face slot when that changed. The calibration stays: the
    /// values keep the face model's own scale.
    pub fn select_cheek(&self, id: Option<&str>) -> Result<TrackingStateView, String> {
        let mut guard = lock(&self.shared.store);
        let store = usable(&mut guard)?;

        let before = store.settings().cheek_model_id.clone();
        store.select_cheek(id).map_err(|error| error.to_string())?;

        if store.settings().cheek_model_id != before {
            apply_slot(&self.shared.tracker, store, TrackingSlot::Face);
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
            apply_slot(&self.shared.tracker, store, slot);
        }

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
        self.shared.output.configure(output);

        Ok(self.view_of(Some(&*store)))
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
            self.shared.gaze_reset.load(Ordering::Relaxed),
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
        self.unsubscribe_landmarks();

        if !self.shared.tracker.shutdown(SHUTDOWN_TIMEOUT) {
            tracing::warn!("a tracking thread did not end in time");
        }

        if !self.shared.output.stop(SHUTDOWN_TIMEOUT) {
            tracing::warn!("the OSC output thread did not end in time");
        }
    }
}

/// The store, or the message for a service without one.
fn usable(store: &mut Option<ModelStore>) -> Result<&mut ModelStore, String> {
    store.as_mut().ok_or_else(|| UNUSABLE.to_owned())
}

/// Loads both slots' selected models, once, at startup.
fn load_selected(shared: &Shared) {
    let guard = lock(&shared.store);

    if let Some(store) = guard.as_ref() {
        apply_slot(&shared.tracker, store, TrackingSlot::Eye);
        apply_slot(&shared.tracker, store, TrackingSlot::Face);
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

/// Clears the LEAP gaze calibration once, after the sign change. LEAP gaze now has one
/// fixed sign for a picture that shows the eye as someone facing the user sees it, so
/// saved LEAP gaze values were made on the other sign and no longer fit. The saved
/// gaze is dropped in any case, and the live one is reset when LEAP is the calibrated
/// type. Runs once: the store records it.
///
/// Returns whether a calibration was cleared in this run.
fn clear_leap_gaze(store: &mut ModelStore, calibration: &CalibrationService) -> bool {
    if store.settings().leap_gaze_sign {
        return false;
    }

    let live = store.calibrated(TrackingSlot::Eye) == Some(ModelKind::EtvrLeap);
    let saved = store
        .stashed(ModelKind::EtvrLeap)
        .is_some_and(|items| items.contains_key("gaze"));

    if live {
        // A failed reset leaves the flag unset, so the next start tries again.
        if let Err(error) = calibration.swap_items(&["gaze"], &BTreeMap::new()) {
            tracing::warn!("cannot clear the LEAP gaze calibration: {error}");

            return false;
        }
    }

    if let Err(error) = store.finish_leap_gaze_sign() {
        tracing::warn!("cannot record the LEAP gaze clearing: {error}");
    }

    live || saved
}

/// Clears the LEAP eyelid calibration once, after the lid became the eye aspect
/// ratio. Saved LEAP eyelid values were distances on another scale, so they no longer
/// fit. The saved eyelid is dropped in any case, and the live one is reset when LEAP
/// is the calibrated type. Runs once: the store records it.
///
/// Returns whether a calibration was cleared in this run.
fn clear_leap_eyelid(store: &mut ModelStore, calibration: &CalibrationService) -> bool {
    if store.settings().leap_lid_ratio {
        return false;
    }

    let live = store.calibrated(TrackingSlot::Eye) == Some(ModelKind::EtvrLeap);
    let saved = store
        .stashed(ModelKind::EtvrLeap)
        .is_some_and(|items| items.contains_key("eyelid"));

    if live {
        // A failed reset leaves the flag unset, so the next start tries again.
        if let Err(error) = calibration.swap_items(&["eyelid"], &BTreeMap::new()) {
            tracing::warn!("cannot clear the LEAP eyelid calibration: {error}");

            return false;
        }
    }

    if let Err(error) = store.finish_leap_lid_ratio() {
        tracing::warn!("cannot record the LEAP eyelid clearing: {error}");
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

            let cheek = match slot {
                TrackingSlot::Eye => None,
                TrackingSlot::Face => store.read_cheek(),
            };

            tracker.load(LoadRequest {
                kind: entry.kind,
                bytes: Arc::from(bytes),
                provider: settings.processor.provider(),
                cpu_threads: usize::try_from(settings.cpu_threads).unwrap_or(1),
                cheek: cheek.map(|file| file.map(Arc::from).map_err(|error| error.to_string())),
            });
        }
        Some(Err(error)) => tracker.report_failure(slot, entry.kind, error.to_string()),
        None => tracker.unload(slot),
    }
}

/// What the Babble module should take over: what a model is chosen for, whether or not it
/// runs now. Changing the claims restarts the module, so a pause or a reload must not.
fn claims_of(store: &ModelStore) -> Claims {
    let chosen = |slot| store.slot_settings(slot).model_id.is_some();

    Claims {
        eyes: chosen(TrackingSlot::Eye),
        face: chosen(TrackingSlot::Face),
    }
}

/// The state as the UI shows it. Without a store, nothing is usable and every slot is off.
fn view(
    store: Option<&ModelStore>,
    tracker: &Tracker,
    calibration_swap: CalibrationSwapView,
    output_status: OutputStatus,
    eyelid_reset: bool,
    gaze_reset: bool,
) -> TrackingStateView {
    let defaults = TrackingSettings::default();
    let settings = store.map_or(&defaults, ModelStore::settings);

    let eye = slot_view(store, tracker, TrackingSlot::Eye);
    let face = slot_view(store, tracker, TrackingSlot::Face);

    // The tracker's word is about the model that was loaded, so it counts only while
    // one is chosen.
    let cheek_model_id = settings.cheek_model_id.clone();
    let cheek_error = cheek_model_id
        .as_ref()
        .and_then(|_| tracker.status(TrackingSlot::Face).cheek_error);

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
        paused: tracker.is_paused(),
        models: settings.models.clone(),
        eye,
        face,
        cheek_model_id,
        cheek_error,
        axes,
        calibration_swap,
        output: settings.output.clone(),
        output_status,
        eyelid_reset,
        gaze_reset,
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
