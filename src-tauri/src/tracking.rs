//! Connects the tracking crate to the app: frames in, camera views, thread lifetime.

use std::sync::Arc;
use std::time::{Duration, Instant};

use codec::FRAME_PIXELS;
use tracking::frames::CameraRole;
use tracking::preprocess::View;
use tracking::service::Tracker;
use tracking::source::TrackingSource;

use crate::frames::FrameTap;
use crate::settings::CameraView;

// Both crates name this size, so a change in one must not go unnoticed.
const _: () = assert!(FRAME_PIXELS == tracking::frames::FRAME_PIXELS);

/// How long each worker gets to end when the app exits.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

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

/// Owns the tracker for the app's lifetime.
pub struct TrackingService {
    tracker: Arc<Tracker>,
}

impl TrackingService {
    /// Builds the service with no threads running yet.
    pub fn new(views: &[CameraView; 3]) -> Self {
        let service = Self {
            tracker: Arc::default(),
        };
        service.set_views(views);

        service
    }

    /// What the frame forwarder calls for each frame. Frames are copied only while a
    /// model needs them.
    pub fn tap(&self) -> FrameTap {
        let tracker = Arc::clone(&self.tracker);

        Arc::new(move |frame| tracker.publish_frame(frame.stream, &frame.pixels))
    }

    /// Starts the threads. They block until a model is loaded.
    pub fn spawn(&self) {
        if let Err(error) = self.tracker.spawn() {
            tracing::error!("cannot start the tracking threads: {error}");
        }
    }

    /// Applies the camera views. Tile zoom and rotation change what models read.
    pub fn set_views(&self, views: &[CameraView; 3]) {
        for (role, view) in CameraRole::ALL.into_iter().zip(views) {
            self.tracker.set_view(role, view_of(view));
        }
    }

    /// The source for the calibration engine, on the clock that starts at `zero`.
    pub fn source(&self, zero: Instant) -> TrackingSource {
        self.tracker.source(zero)
    }

    /// The tracker, for the commands that load models and read their state.
    pub fn tracker(&self) -> &Tracker {
        &self.tracker
    }

    /// Ends the threads and frees the sessions.
    pub fn shutdown(&self) {
        if !self.tracker.shutdown(SHUTDOWN_TIMEOUT) {
            tracing::warn!("a tracking thread did not end in time");
        }
    }
}
