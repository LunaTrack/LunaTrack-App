//! Everything tracking runs, behind one handle.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::adapter::{ModelKind, TrackingSlot};
use crate::frames::{CameraRole, FrameSlots, Pixels};
use crate::preprocess::Crop;
use crate::source::TrackingSource;
use crate::stats::SlotStats;
use crate::worker::{Landmarks, LoadRequest, SlotStatus, Worker};

/// Landmarks older than this are not shown: the model stopped, or the camera did.
const LANDMARK_MAX_AGE: Duration = Duration::from_millis(500);

/// The frame slots and the two workers.
pub struct Tracker {
    frames: Arc<FrameSlots>,
    eye: Worker,
    face: Worker,
}

impl Default for Tracker {
    fn default() -> Self {
        let frames = Arc::new(FrameSlots::default());

        Self {
            eye: Worker::new(TrackingSlot::Eye, Arc::clone(&frames)),
            face: Worker::new(TrackingSlot::Face, Arc::clone(&frames)),
            frames,
        }
    }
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

    /// Takes a decoded frame that just arrived. Cheap while no model needs it.
    pub fn publish_frame(&self, stream: u8, pixels: &Pixels) {
        self.frames.publish(stream, pixels, Instant::now());
    }

    /// Sets the part of a camera's frames the model reads.
    pub fn set_crop(&self, role: CameraRole, crop: Crop) {
        self.frames.set_crop(role, crop);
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
        // Both get the command first, so one stuck thread doesn't hold up the other.
        self.eye.request_stop();
        self.face.request_stop();

        let eye = self.eye.stop(timeout);
        let face = self.face.stop(timeout);

        eye && face
    }
}
