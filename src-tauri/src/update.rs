//! The firmware update as the frontend sees it: choosing a file and a task that
//! keeps running whichever page is open.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use client::{Client, UpdatePhase, inspect_image};
use serde::Serialize;
use tauri::ipc::Channel;
use tokio::sync::Notify;

/// No image can be larger than the flash that holds it. The real limit, the
/// update partition's, stays the device's to check.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// A file that passed the local checks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareFile {
    /// File name, without its directory.
    pub name: String,

    /// Size in bytes.
    pub bytes: u64,

    /// C5 identity of the image.
    pub identity: String,
}

/// The chosen image, read once so that what was checked is what gets sent.
struct Chosen {
    image: Arc<[u8]>,
    identity: String,
}

/// The chosen image and the running update.
#[derive(Default)]
pub struct UpdateHub {
    chosen: Mutex<Option<Chosen>>,

    /// Cancels the running update; `None` when there is none.
    running: Mutex<Option<Arc<Notify>>>,
}

/// Reads a firmware file and refuses one that cannot be an update image.
///
/// # Errors
/// Why the file cannot be used, for the UI.
pub fn read_firmware(path: &Path) -> Result<(FirmwareFile, Arc<[u8]>), String> {
    let cannot = |error: std::io::Error| format!("cannot read the file: {error}");

    let bytes = std::fs::metadata(path).map_err(cannot)?.len();

    if bytes > MAX_FILE_BYTES {
        return Err("this file is larger than any firmware image".to_owned());
    }

    let image = std::fs::read(path).map_err(cannot)?;
    let identity = inspect_image(&image).map_err(|refusal| refusal.to_string())?;
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());

    Ok((
        FirmwareFile {
            name,
            bytes,
            identity,
        },
        image.into(),
    ))
}

/// Marks the update as over when its task ends.
struct Finished(Arc<UpdateHub>);

impl Drop for Finished {
    fn drop(&mut self) {
        *self
            .0
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl UpdateHub {
    /// Remembers the image for [`start`](Self::start).
    ///
    /// # Errors
    /// While an update runs: the page would show another file than the one going in.
    pub fn choose(&self, file: &FirmwareFile, image: Arc<[u8]>) -> Result<(), String> {
        if self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            return Err("an update is running".to_owned());
        }

        *self.chosen.lock().unwrap_or_else(PoisonError::into_inner) = Some(Chosen {
            image,
            identity: file.identity.clone(),
        });

        Ok(())
    }

    /// Starts the update of the chosen image on its own task. The chosen image
    /// stays, so a failed update can be tried again.
    ///
    /// # Errors
    /// When nothing is chosen, or an update is running already.
    pub fn start(
        self: &Arc<Self>,
        client: Arc<Client>,
        channel: Channel<UpdatePhase>,
    ) -> Result<(), String> {
        let (image, identity) = self
            .chosen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|chosen| (Arc::clone(&chosen.image), chosen.identity.clone()))
            .ok_or_else(|| "no firmware file is chosen".to_owned())?;

        let cancel = Arc::new(Notify::new());

        {
            let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);

            if running.is_some() {
                return Err("an update is running already".to_owned());
            }

            *running = Some(Arc::clone(&cancel));
        }

        let hub = Arc::clone(self);

        tauri::async_runtime::spawn(async move {
            // Also when the task panics, or no update could ever start again.
            let _finished = Finished(hub);

            let report = |phase: UpdatePhase| {
                // A frontend that went away cannot change how the update ends.
                if let Err(error) = channel.send(phase) {
                    tracing::warn!(%error, "update progress not delivered");
                }
            };

            client
                .install_firmware(image, &identity, cancel, report)
                .await;
        });

        Ok(())
    }

    /// Asks the running update to cancel, if there is one.
    pub fn cancel(&self) {
        if let Some(cancel) = &*self.running.lock().unwrap_or_else(PoisonError::into_inner) {
            cancel.notify_one();
        }
    }
}
