//! Everything tracking runs, behind one handle.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::adapter::{ModelKind, TrackingSlot};
use crate::frames::{CameraRole, FrameSlots, Pixels};
use crate::player::{Player, ReplaySink, ReplayStatus};
use crate::preprocess::Crop;
use crate::recorder::{Recorder, RecorderStatus};
use crate::recording::{RecordingError, RecordingHeader};
use crate::source::TrackingSource;
use crate::stats::SlotStats;
use crate::worker::{Landmarks, LoadRequest, SlotStatus, Worker};

/// Landmarks older than this are not shown: the model stopped, or the camera did.
const LANDMARK_MAX_AGE: Duration = Duration::from_millis(500);

/// What to record.
#[derive(Debug, Clone)]
pub struct RecordRequest {
    /// The camera streams, 0 to 2.
    pub cameras: Vec<u8>,

    /// The recording ends on its own after this long.
    pub max: Duration,
    pub started_unix_ms: u64,

    /// The device's camera settings, kept in the header.
    pub sensor: serde_json::Value,
}

/// The frame slots and the two workers.
pub struct Tracker {
    frames: Arc<FrameSlots>,
    eye: Worker,
    face: Worker,

    /// The last recording, running or ended; kept so its status can be shown.
    recorder: Mutex<Option<Recorder>>,

    /// The last replay, running or ended.
    player: Mutex<Option<Player>>,

    /// While set, live frames don't reach the models: the replay feeds them.
    replaying: Arc<AtomicBool>,
}

impl Default for Tracker {
    fn default() -> Self {
        let frames = Arc::new(FrameSlots::default());

        Self {
            eye: Worker::new(TrackingSlot::Eye, Arc::clone(&frames)),
            face: Worker::new(TrackingSlot::Face, Arc::clone(&frames)),
            frames,
            recorder: Mutex::default(),
            player: Mutex::default(),
            replaying: Arc::default(),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Tracker {
    fn worker(&self, slot: TrackingSlot) -> &Worker {
        match slot {
            TrackingSlot::Eye => &self.eye,
            TrackingSlot::Face => &self.face,
        }
    }

    /// Starts the threads. They block until a model is loaded.
    pub fn spawn(&self) -> std::io::Result<()> {
        self.eye.spawn()?;
        self.face.spawn()
    }

    /// Takes a decoded frame that just arrived. Cheap while no model needs it and
    /// nothing records. While a replay runs or tracking is paused, the models don't
    /// see it.
    pub fn publish_frame(&self, stream: u8, pixels: &Pixels) {
        let now = Instant::now();

        if let Some(recorder) = lock(&self.recorder).as_ref() {
            recorder.frame(stream, pixels, now);
        }

        if !self.is_replaying() {
            self.frames.publish(stream, pixels, now);
        }
    }

    /// Stops running the models, or runs them again. They stay open, so tracking goes on
    /// with the next frame. Recording isn't affected, and a replay plays on without
    /// reaching the models.
    pub fn set_paused(&self, paused: bool) {
        self.frames.set_paused(paused);
    }

    /// Whether the models are paused.
    pub fn is_paused(&self) -> bool {
        self.frames.is_paused()
    }

    /// Sets the part of a camera's frames the model reads.
    pub fn set_crop(&self, role: CameraRole, crop: Crop) {
        self.frames.set_crop(role, crop);

        if let Some(recorder) = lock(&self.recorder).as_ref() {
            recorder.crop(role, crop, Instant::now());
        }
    }

    /// Starts recording live frames to `path`, ending a recording that runs.
    pub fn start_recording(
        &self,
        path: &Path,
        request: RecordRequest,
    ) -> Result<(), RecordingError> {
        let header = RecordingHeader {
            started_unix_ms: request.started_unix_ms,
            cameras: request.cameras,
            crops: CameraRole::ALL.map(|role| self.frames.crop(role)),
            sensor: request.sensor,
        };

        let mut recorder = lock(&self.recorder);

        // The old one first, so two never write at once.
        if let Some(old) = recorder.take() {
            old.stop();
        }

        *recorder = Some(Recorder::start(path, &header, request.max)?);

        Ok(())
    }

    /// Ends the recording and returns how it ended; `None` if there never was one.
    pub fn stop_recording(&self) -> Option<RecorderStatus> {
        lock(&self.recorder).as_ref().map(Recorder::stop)
    }

    /// The last recording's status.
    pub fn recording_status(&self) -> Option<RecorderStatus> {
        lock(&self.recorder).as_ref().map(Recorder::status)
    }

    /// Plays `path` to the models in place of the live frames, ending a replay that
    /// runs. `preview` also gets every replayed frame, for the UI.
    pub fn start_replay(
        &self,
        path: &Path,
        looping: bool,
        mut preview: ReplaySink,
    ) -> Result<(), RecordingError> {
        let mut player = lock(&self.player);

        // Its thread clears the flag when it ends, so it must be gone before the flag is set.
        if let Some(old) = player.take() {
            old.stop();
        }

        let frames = Arc::clone(&self.frames);
        let sink: ReplaySink = Box::new(move |stream, pixels| {
            frames.publish(stream, pixels, Instant::now());
            preview(stream, pixels);
        });

        let replaying = Arc::clone(&self.replaying);
        let ended = Box::new(move || replaying.store(false, Ordering::Release));

        self.replaying.store(true, Ordering::Release);
        match Player::start(path, looping, sink, ended) {
            Ok(started) => {
                *player = Some(started);

                Ok(())
            }
            Err(error) => {
                self.replaying.store(false, Ordering::Release);

                Err(error)
            }
        }
    }

    /// Ends the replay; live frames reach the models again.
    pub fn stop_replay(&self) -> Option<ReplayStatus> {
        lock(&self.player).as_ref().map(Player::stop)
    }

    /// The last replay's status.
    pub fn replay_status(&self) -> Option<ReplayStatus> {
        lock(&self.player).as_ref().map(Player::status)
    }

    /// The flag that is set while a replay feeds the models, for others that hold the
    /// live frames back too.
    pub fn replaying_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.replaying)
    }

    /// Whether a replay feeds the models now.
    pub fn is_replaying(&self) -> bool {
        self.replaying.load(Ordering::Acquire)
    }

    /// The newest landmarks of a camera, unless they are older than [`LANDMARK_MAX_AGE`]
    /// at `now`.
    pub fn landmarks(&self, role: CameraRole, now: Instant) -> Option<Landmarks> {
        let slot = match role {
            CameraRole::Face => TrackingSlot::Face,
            CameraRole::LeftEye | CameraRole::RightEye => TrackingSlot::Eye,
        };

        self.worker(slot)
            .landmarks(role)
            .filter(|found| now.saturating_duration_since(found.arrived) <= LANDMARK_MAX_AGE)
    }

    /// The source for the calibration engine, on the clock that starts at `zero`.
    pub fn source(&self, zero: Instant) -> TrackingSource {
        TrackingSource::new(
            zero,
            Arc::clone(&self.frames),
            [self.eye.shared(), self.face.shared()],
        )
    }

    /// Opens a model in the slot of its type, replacing the current one.
    pub fn load(&self, request: LoadRequest) {
        self.worker(request.kind.slot()).load(request);
    }

    /// Closes a slot's model.
    pub fn unload(&self, slot: TrackingSlot) {
        self.worker(slot).unload();
    }

    /// Shows a slot as failed with `message`, and closes its model.
    pub fn report_failure(&self, slot: TrackingSlot, kind: ModelKind, message: String) {
        self.worker(slot).fail(kind, message);
    }

    /// A slot's state.
    pub fn status(&self, slot: TrackingSlot) -> SlotStatus {
        self.worker(slot).status()
    }

    /// A slot's timings.
    pub fn stats(&self, slot: TrackingSlot) -> SlotStats {
        self.worker(slot).stats(Instant::now())
    }

    /// Ends both threads and frees their sessions, waiting up to `timeout` for each.
    /// Returns whether both ended.
    pub fn shutdown(&self, timeout: Duration) -> bool {
        self.stop_replay();
        self.stop_recording();

        // Both get the command first, so one stuck thread doesn't hold up the other.
        self.eye.request_stop();
        self.face.request_stop();

        let eye = self.eye.stop(timeout);
        let face = self.face.stop(timeout);

        eye && face
    }
}
