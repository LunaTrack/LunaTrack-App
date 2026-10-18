//! Shared application state managed by Tauri.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use client::Client;

use crate::frames::FrameHub;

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
        Self {
            client: Mutex::new(client),
            startup_error,
            frames,
            state_dir,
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
