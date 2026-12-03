//! Shared application state managed by Tauri.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use client::Client;

use crate::calibration::CalibrationService;
use crate::frames::FrameHub;
use crate::mjpeg::MjpegBridge;
use crate::settings::UiSettings;
use crate::tracking::TrackingService;
use crate::update::UpdateHub;

/// What the commands share: the networking client, the frame fan-out and, in
/// development builds, the embedded simulator.
pub struct AppState {
    /// The client, or `None` when it failed to start (see `startup_error`) or
    /// has been shut down.
    client: Mutex<Option<Arc<Client>>>,

    /// Why the client could not start, for the UI.
    startup_error: Option<String>,

    /// Delivers decoded frames to the frontend channel.
    pub frames: FrameHub,

    /// Directory for the app's persistent state (client sessions, simulator
    /// session store).
    state_dir: PathBuf,

    /// Display preferences, persisted as `ui_settings.json` in `state_dir`.
    settings: Mutex<UiSettings>,

    /// Calibration files, engine and jobs; memory-only without a state dir.
    calibration: CalibrationService,

    /// The tracking models and their threads.
    tracking: TrackingService,

    /// Serves the cameras as MJPEG on localhost, for other tracking apps.
    bridge: MjpegBridge,

    /// The chosen firmware image and the running update.
    pub update: Arc<UpdateHub>,

    /// The simulator started by `start_embedded_sim`.
    #[cfg(feature = "embedded-sim")]
    pub sim: Mutex<Option<sim::SimHandle>>,
}

impl AppState {
    /// State around a running client whose files live in `state_dir`.
    pub fn new(client: Client, frames: FrameHub, state_dir: PathBuf) -> Self {
        Self::build(Some(Arc::new(client)), None, frames, state_dir)
    }

    /// State for an app whose client could not start; every command that needs
    /// the client answers with `error`.
    pub fn failed(error: String) -> Self {
        Self::build(None, Some(error), FrameHub::idle(), PathBuf::new())
    }

    fn build(
        client: Option<Arc<Client>>,
        startup_error: Option<String>,
        frames: FrameHub,
        state_dir: PathBuf,
    ) -> Self {
        // Without a state directory (failed start) the settings stay in memory.
        let settings = if state_dir.as_os_str().is_empty() {
            UiSettings::default()
        } else {
            UiSettings::load(&state_dir)
        };

        // An empty `state_dir` makes the service keep everything in memory.
        let calibration = CalibrationService::new(&state_dir);

        let tracking = TrackingService::new(&settings.camera_views, &state_dir);
        let bridge = MjpegBridge::new(&settings.camera_views);

        // The client has one tap, so the models and the bridge share it.
        if let Some(client) = &client {
            let tracking_tap = tracking.tap();
            let bridge_tap = bridge.tap();

            client.set_frame_tap(Arc::new(move |frame| {
                tracking_tap(frame);
                bridge_tap(frame);
            }));
        }

        Self {
            client: Mutex::new(client),
            startup_error,
            frames,
            state_dir,
            settings: Mutex::new(settings),
            calibration,
            tracking,
            bridge,
            update: Arc::default(),
            #[cfg(feature = "embedded-sim")]
            sim: Mutex::new(None),
        }
    }

    /// The running client, or a short message saying why there is none.
    pub fn client(&self) -> Result<Arc<Client>, String> {
        lock(&self.client).clone().ok_or_else(|| {
            self.startup_error
                .clone()
                .unwrap_or_else(|| "the client is not running".to_owned())
        })
    }

    /// Directory for the app's persistent state.
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// The calibration service.
    pub fn calibration(&self) -> &CalibrationService {
        &self.calibration
    }

    /// The tracking models and their threads.
    pub fn tracking(&self) -> &TrackingService {
        &self.tracking
    }

    /// The MJPEG bridge.
    pub fn bridge(&self) -> &MjpegBridge {
        &self.bridge
    }

    /// The current display preferences.
    pub fn ui_settings(&self) -> UiSettings {
        lock(&self.settings).clone()
    }

    /// Normalizes, stores and persists `settings`; returns what was stored.
    ///
    /// The new value stays in memory even if saving fails, like the registry.
    pub fn set_ui_settings(&self, settings: UiSettings) -> Result<UiSettings, String> {
        let settings = settings.normalized();
        *lock(&self.settings) = settings.clone();

        // Models see each camera the way the Tracking page shows it.
        self.tracking.set_views(&settings.camera_views);
        self.bridge.set_views(&settings.camera_views);

        if !self.state_dir.as_os_str().is_empty() {
            settings
                .save(&self.state_dir)
                .map_err(|error| format!("cannot save the UI settings: {error}"))?;
        }

        Ok(settings)
    }

    /// Why the client failed to start, if it did.
    pub fn startup_error(&self) -> Option<&str> {
        self.startup_error.as_deref()
    }

    /// Removes the client so it can be shut down. Later commands fail cleanly.
    pub fn take_client(&self) -> Option<Arc<Client>> {
        lock(&self.client).take()
    }
}

/// Locks a mutex, treating poisoning as recoverable: the guarded values stay
/// consistent because no code panics while holding them.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
