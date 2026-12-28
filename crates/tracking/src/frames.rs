//! The newest frame of each camera, shared between the frame tap and the workers.
//!
//! Only the latest frame matters, so a slower worker skips frames instead of
//! falling behind. Frames carry no capture time, so arrival time stands in for it
//! and also tells when a camera has stopped: no event marks that per stream.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::preprocess::Crop;

/// Side of a decoded camera frame.
pub const FRAME_SIDE: usize = 224;

/// Pixels in a decoded camera frame.
pub const FRAME_PIXELS: usize = FRAME_SIDE * FRAME_SIDE;

/// One camera frame: grayscale, row-major.
pub type Pixels = [u8; FRAME_PIXELS];

/// How long a camera can stay silent before it counts as missing. The cameras
/// run at 24.6 fps or faster, so this is at least six lost frames.
pub const STALE_AFTER: Duration = Duration::from_millis(250);

/// What a camera looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CameraRole {
    LeftEye,
    RightEye,
    Face,
}

impl CameraRole {
    /// Every role, in stream order.
    pub const ALL: [Self; 3] = [Self::LeftEye, Self::RightEye, Self::Face];

    /// The role of a camera stream.
    pub fn from_stream(stream: u8) -> Option<Self> {
        Self::ALL.get(usize::from(stream)).copied()
    }

    /// Position in per-role arrays, which is also the stream number.
    pub fn index(self) -> usize {
        self as usize
    }
}

/// A frame's details, without its pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameInfo {
    /// Counts this camera's frames, from 1.
    pub seq: u64,
    pub arrived: Instant,
    /// The part of the frame the model reads.
    pub crop: Crop,
}

/// Everything kept per camera.
struct Stream {
    pixels: Box<Pixels>,
    seq: u64,
    arrived: Option<Instant>,
    crop: Crop,

    /// Frames are only copied while a worker needs them.
    wanted: bool,
}

struct Shared {
    streams: [Stream; 3],

    /// While set, no frame is taken, so the workers rest with their models open.
    paused: bool,

    /// Ends every wait when it changes, so a worker can get to its commands.
    wakes: u64,
}

/// The newest frame per camera.
pub struct FrameSlots {
    shared: Mutex<Shared>,
    changed: Condvar,
}

impl Default for FrameSlots {
    fn default() -> Self {
        let stream = || Stream {
            pixels: Box::new([0; FRAME_PIXELS]),
            seq: 0,
            arrived: None,
            crop: Crop::FULL,
            wanted: false,
        };

        Self {
            shared: Mutex::new(Shared {
                streams: [stream(), stream(), stream()],
                paused: false,
                wakes: 0,
            }),
            changed: Condvar::new(),
        }
    }
}

impl FrameSlots {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores a frame that arrived just now, if a worker needs it and tracking isn't
    /// paused.
    pub fn publish(&self, stream: u8, pixels: &Pixels, arrived: Instant) {
        let Some(role) = CameraRole::from_stream(stream) else {
            return;
        };

        let mut shared = self.lock();
        if shared.paused {
            return;
        }

        let stream = &mut shared.streams[role.index()];

        if stream.wanted {
            stream.pixels.copy_from_slice(pixels);
            stream.seq += 1;
            stream.arrived = Some(arrived);

            self.changed.notify_all();
        }
    }

    /// Says whether frames of these cameras are needed.
    pub fn set_wanted(&self, roles: &[CameraRole], wanted: bool) {
        let mut shared = self.lock();

        for role in roles {
            shared.streams[role.index()].wanted = wanted;
        }
    }

    /// Stops taking frames, or takes them again. Pausing also forgets the frames that
    /// are here, so every camera counts as missing at once and none is read late,
    /// after the pause.
    pub fn set_paused(&self, paused: bool) {
        let mut shared = self.lock();

        shared.paused = paused;
        if paused {
            for stream in &mut shared.streams {
                stream.arrived = None;
            }
        }
    }

    /// Whether frames are held back.
    pub fn is_paused(&self) -> bool {
        self.lock().paused
    }

    /// Sets the part of a camera's frames the model reads.
    pub fn set_crop(&self, role: CameraRole, crop: Crop) {
        self.lock().streams[role.index()].crop = crop;
    }

    /// The part of a camera's frames the model reads.
    pub fn crop(&self, role: CameraRole) -> Crop {
        self.lock().streams[role.index()].crop
    }

    /// Blocks until a camera in `roles` has a frame newer than `seen`, up to
    /// `timeout`, or until [`Self::wake`]. Returns whether there is one.
    pub fn wait_for_new(&self, roles: &[CameraRole], seen: &[u64; 3], timeout: Duration) -> bool {
        let newer = |shared: &Shared| {
            roles.iter().any(|role| {
                let stream = &shared.streams[role.index()];

                // A pause forgets a frame by its arrival; its number stays.
                stream.arrived.is_some() && stream.seq > seen[role.index()]
            })
        };

        let guard = self.lock();
        let wakes = guard.wakes;
        let (guard, _) = self
            .changed
            .wait_timeout_while(guard, timeout, |shared| {
                shared.wakes == wakes && !newer(shared)
            })
            .unwrap_or_else(PoisonError::into_inner);

        newer(&guard)
    }

    /// Ends every current [`Self::wait_for_new`].
    pub fn wake(&self) {
        self.lock().wakes += 1;
        self.changed.notify_all();
    }

    /// Copies a camera's frame into `out` if it's newer than `seen`.
    pub fn copy_if_newer(
        &self,
        role: CameraRole,
        seen: u64,
        out: &mut Pixels,
    ) -> Option<FrameInfo> {
        let shared = self.lock();
        let stream = &shared.streams[role.index()];

        if stream.seq <= seen {
            return None;
        }

        out.copy_from_slice(stream.pixels.as_slice());

        Some(FrameInfo {
            seq: stream.seq,
            arrived: stream.arrived?,
            crop: stream.crop,
        })
    }

    /// Whether a camera delivered a frame recently enough to count as there.
    pub fn is_fresh(&self, role: CameraRole, now: Instant) -> bool {
        self.lock().streams[role.index()]
            .arrived
            .is_some_and(|arrived| now.saturating_duration_since(arrived) < STALE_AFTER)
    }
}
