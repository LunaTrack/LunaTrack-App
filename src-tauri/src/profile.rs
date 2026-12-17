//! The capture profile: the camera and LED settings this PC keeps for each
//! device, in `capture_profiles.json` in the state directory.
//!
//! The PC is the source of truth for the capture domain. Each connection, and
//! each AG32 restart, reads the device's values and sends the ones that differ
//! from the profile, before capture can start. A device the PC has no profile
//! for gives its values to a new one. Every change the device accepts from
//! this PC goes into the profile, so the device's flash is written only when
//! the user asks for it ("Save to device") or turns on saving automatically.
//!
//! The protocol cannot read what the device has saved, so the profile records
//! what this PC last saved there. That record is wrong only when another PC
//! saves or the device is reset to factory settings elsewhere.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use client::{CaptureView, Client, ClientError, ClientEvent, DeviceEvent, SessionState};
use protocol::{
    CAPTURE_PARAMS, ConfigEntry, ConfigOp, Configure, PARAM_WILDCARD, ParamKind, ReasonCode,
    TARGET_GLOBAL, capture_param as cp,
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::settings::CameraCrop;
use crate::state::lock;

/// File name inside the state directory.
const FILE_NAME: &str = "capture_profiles.json";

/// Suffix of the temporary file used for atomic saves.
const TEMP_SUFFIX: &str = ".tmp";

/// How long automatic saving waits after the last change, so a dragged slider
/// costs one flash write and not one per step.
pub const AUTO_SAVE_DELAY: Duration = Duration::from_secs(3);

/// Cameras of the device.
const CAMERAS: u8 = 3;

/// Every target, in the order a push sends them: the global settings first,
/// since the clock and turbo mode change what the cameras' values mean.
const TARGETS: [u8; 4] = [TARGET_GLOBAL, 0, 1, 2];

/// A parameter of one target.
pub type Key = (u8, u8);

/// Values by parameter and target.
pub type Values = BTreeMap<Key, i32>;

/// The capture parameters the device saves, with their targets: everything
/// writable except `RAW_REG`, which bypasses the parameter model.
pub fn saved_keys() -> Vec<Key> {
    CAPTURE_PARAMS
        .iter()
        .filter(|def| !def.read_only && def.id != cp::RAW_REG)
        .flat_map(|def| {
            let targets: Vec<u8> = match def.kind {
                ParamKind::Global => vec![TARGET_GLOBAL],
                ParamKind::Camera => (0..CAMERAS).collect(),
                ParamKind::Text => Vec::new(),
            };

            targets.into_iter().map(move |target| (def.id, target))
        })
        .collect()
}

/// Whether a parameter needs capture stopped, or disturbs the frames when it
/// changes during capture (the crop window), so a push restarts capture.
pub fn needs_restart(param: u8) -> bool {
    param == cp::ROI_X
        || param == cp::ROI_Y
        || CAPTURE_PARAMS
            .iter()
            .any(|def| def.id == param && def.stopped)
}

/// Where a parameter goes in a push of one target. The device checks a request
/// in order, so the scale goes before the window it bounds, `FPS_UNLOCK` before
/// the target it allows, and the timing before the exposure it rounds.
fn push_rank(param: u8) -> u16 {
    match param {
        cp::TURBO_ENABLE => 0,
        cp::XCLK_KHZ => 1,
        cp::ROI_SCALE => 2,
        cp::ROI_X => 3,
        cp::ROI_Y => 4,
        cp::FPS_UNLOCK => 5,
        cp::FPS_TARGET => 6,
        cp::HBLANK_PIXELS => 7,
        cp::VBLANK_ROWS => 8,
        other => 16 + u16::from(other),
    }
}

/// The requests that turn `device` into `profile`, one per target that differs,
/// globals first. Values only `device` has are left alone.
///
/// The crop window always goes as its triple, since a scale sent alone
/// re-centres the window, and a frame rate target with its unlock, since the
/// device checks the target against the unlock in effect after the request.
pub fn push_requests(profile: &Values, device: &Values) -> Vec<Vec<ConfigEntry>> {
    let differs = |key: &Key| matches!((profile.get(key), device.get(key)), (Some(want), Some(have)) if want != have);

    TARGETS
        .iter()
        .filter_map(|&target| {
            let mut params: Vec<u8> = profile
                .keys()
                .filter(|key| key.1 == target && differs(key))
                .map(|key| key.0)
                .collect();

            // Partners go along, so the device checks them together.
            let groups: [&[u8]; 2] = [
                &[cp::ROI_SCALE, cp::ROI_X, cp::ROI_Y],
                &[cp::FPS_UNLOCK, cp::FPS_TARGET],
            ];
            for group in groups {
                if group.iter().any(|param| params.contains(param)) {
                    for param in group {
                        if !params.contains(param) && profile.contains_key(&(*param, target)) {
                            params.push(*param);
                        }
                    }
                }
            }

            if params.is_empty() {
                return None;
            }

            params.sort_by_key(|param| push_rank(*param));

            Some(
                params
                    .into_iter()
                    .map(|param| ConfigEntry::numeric(param, target, profile[&(param, target)]))
                    .collect(),
            )
        })
        .collect()
}

/// The saved parameters among `entries`, as values.
pub fn saved_values(entries: &[ConfigEntry]) -> Values {
    let keys = saved_keys();

    entries
        .iter()
        .filter_map(|entry| match entry {
            ConfigEntry::Numeric {
                param,
                target,
                value,
            } if keys.contains(&(*param, *target)) => Some(((*param, *target), *value)),
            _ => None,
        })
        .collect()
}

/// One stored value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredValue {
    /// Parameter number.
    pub param: u8,

    /// Camera index or `0xFF` for global.
    pub target: u8,

    /// The value.
    pub value: i32,
}

fn to_stored(values: &Values) -> Vec<StoredValue> {
    values
        .iter()
        .map(|(&(param, target), &value)| StoredValue {
            param,
            target,
            value,
        })
        .collect()
}

fn from_stored(values: &[StoredValue]) -> Values {
    values
        .iter()
        .map(|stored| ((stored.param, stored.target), stored.value))
        .collect()
}

/// What the PC keeps for one device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceProfile {
    /// The capture values this PC wants the device to run.
    pub values: Vec<StoredValue>,

    /// The values this PC last saved on the device, if it ever did.
    pub saved: Option<Vec<StoredValue>>,

    /// The crops the Tracking page and the models use with this device; they
    /// are drawn on its frames, so they belong with its window and flips.
    pub crops: Option<[CameraCrop; 3]>,
}

/// How the device's saved copy compares with the profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceCopy {
    /// This PC has not saved on the device, so it cannot say.
    Unknown,

    /// The device keeps the same values as this PC.
    Same,

    /// The device keeps older values than this PC.
    Older,
}

impl DeviceProfile {
    /// The values as a map.
    pub fn values(&self) -> Values {
        from_stored(&self.values)
    }

    /// How the device's saved copy compares with the profile.
    pub fn device_copy(&self) -> DeviceCopy {
        match &self.saved {
            None => DeviceCopy::Unknown,
            Some(saved) if from_stored(saved) == self.values() => DeviceCopy::Same,
            Some(_) => DeviceCopy::Older,
        }
    }
}

/// Everything in `capture_profiles.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileBook {
    /// Save on the device by itself once changes settle.
    pub auto_save: bool,

    /// Profiles by device id (16 hex digits).
    pub devices: BTreeMap<String, DeviceProfile>,
}

impl ProfileBook {
    /// Loads the book from `dir`. A missing or unreadable file gives an empty
    /// one: the next connection takes the device's values again.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE_NAME);

        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                tracing::warn!(path = %path.display(), %error, "capture profiles corrupt, starting empty");

                Self::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "capture profiles unreadable, starting empty");

                Self::default()
            }
        }
    }

    /// Writes the book atomically: temporary file, then rename.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let path = dir.join(FILE_NAME);
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;

        fs::create_dir_all(dir)?;

        let mut temp = path.clone().into_os_string();
        temp.push(TEMP_SUFFIX);
        let temp = PathBuf::from(temp);

        let written = fs::write(&temp, text).and_then(|()| fs::rename(&temp, &path));
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }

        written
    }

    /// Takes `values` into the device's profile over what it holds. Returns
    /// whether anything changed.
    pub fn adopt(&mut self, device: &str, values: &Values) -> bool {
        let profile = self.devices.entry(device.to_owned()).or_default();
        let mut merged = profile.values();
        let before = merged.clone();

        merged.extend(values.iter().map(|(key, value)| (*key, *value)));
        profile.values = to_stored(&merged);

        merged != before
    }

    /// Records that the device now keeps `values` as its boot defaults.
    pub fn record_saved(&mut self, device: &str, values: &Values) {
        self.devices.entry(device.to_owned()).or_default().saved = Some(to_stored(values));
    }
}

/// Where the connection's profile push stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncPhase {
    /// No device connected.
    Idle,

    /// Reading the device and sending the profile.
    Syncing,

    /// The device runs the profile.
    Synced,

    /// The push failed; `error` says why.
    Failed,
}

/// The profile as the UI shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileView {
    /// The connected device, as hex.
    pub device_id: Option<String>,

    /// Where the push stands.
    pub sync: SyncPhase,

    /// Why the push or the last save failed.
    pub error: Option<String>,

    /// How the device's saved copy compares with the profile.
    pub device_copy: DeviceCopy,

    /// Whether the profile is saved on the device by itself.
    pub auto_save: bool,

    /// A save on the device is running.
    pub saving: bool,
}

/// The connection the profile is about.
#[derive(Clone, Debug)]
struct SyncState {
    device: Option<String>,
    phase: SyncPhase,
    error: Option<String>,
    saving: bool,
}

/// A function that tells the UI about the profile.
pub type Notify = Arc<dyn Fn(&ProfileView) + Send + Sync>;

/// A function run once a device runs its profile, before the UI hears of it.
pub type OnSynced = Arc<dyn Fn(&str) + Send + Sync>;

/// The profiles, the push of the connected device's one, and saving it there.
pub struct CaptureProfiles {
    /// The state directory; empty keeps everything in memory.
    dir: PathBuf,

    book: Mutex<ProfileBook>,
    state: Mutex<SyncState>,

    /// Held for writing while a push or a save talks to the device, and for
    /// reading by every command that changes capture, so neither lands in the
    /// middle of the other and capture cannot start before the push.
    pub gate: RwLock<()>,

    /// Bumped on every profile change, so a delayed automatic save knows
    /// whether a newer change will save instead.
    changes: AtomicU64,

    notify: Mutex<Option<Notify>>,
    on_synced: Mutex<Option<OnSynced>>,
}

impl CaptureProfiles {
    /// The profiles in `dir`, or in memory only when `dir` is empty.
    pub fn new(dir: &Path) -> Self {
        let book = if dir.as_os_str().is_empty() {
            ProfileBook::default()
        } else {
            ProfileBook::load(dir)
        };

        Self {
            dir: dir.to_owned(),
            book: Mutex::new(book),
            state: Mutex::new(SyncState {
                device: None,
                phase: SyncPhase::Idle,
                error: None,
                saving: false,
            }),
            gate: RwLock::new(()),
            changes: AtomicU64::new(0),
            notify: Mutex::new(None),
            on_synced: Mutex::new(None),
        }
    }

    /// Sets what runs once a device runs its profile: bringing its crops into
    /// effect, so the UI reads them when it hears of the push.
    pub fn set_on_synced(&self, on_synced: OnSynced) {
        *lock(&self.on_synced) = Some(on_synced);
    }

    /// Sets the function that tells the UI about changes.
    pub fn set_notify(&self, notify: Notify) {
        *lock(&self.notify) = Some(notify);
    }

    /// The profile as the UI shows it.
    pub fn view(&self) -> ProfileView {
        let state = lock(&self.state).clone();
        let book = lock(&self.book);

        let device_copy = state
            .device
            .as_ref()
            .and_then(|device| book.devices.get(device))
            .map_or(DeviceCopy::Unknown, DeviceProfile::device_copy);

        ProfileView {
            device_id: state.device,
            sync: state.phase,
            error: state.error,
            device_copy,
            auto_save: book.auto_save,
            saving: state.saving,
        }
    }

    /// The crops kept for `device`, if any.
    pub fn crops(&self, device: &str) -> Option<[CameraCrop; 3]> {
        lock(&self.book)
            .devices
            .get(device)
            .and_then(|profile| profile.crops)
    }

    /// Keeps `crops` for the connected device, once its profile is in effect.
    pub fn set_crops(&self, crops: [CameraCrop; 3]) {
        if let Some(device) = self.synced_device() {
            self.keep_crops(&device, crops);
        }
    }

    /// Keeps `crops` for `device`.
    pub fn keep_crops(&self, device: &str, crops: [CameraCrop; 3]) {
        let mut book = lock(&self.book);
        let profile = book.devices.entry(device.to_owned()).or_default();

        if profile.crops != Some(crops) {
            profile.crops = Some(crops);
            self.store(&book);
        }
    }

    /// Turns automatic saving on or off.
    pub fn set_auto_save(&self, enabled: bool) {
        let mut book = lock(&self.book);

        book.auto_save = enabled;
        self.store(&book);
    }

    /// Whether automatic saving is on.
    pub fn auto_save(&self) -> bool {
        lock(&self.book).auto_save
    }

    /// The connected device, while its profile is in effect.
    fn synced_device(&self) -> Option<String> {
        let state = lock(&self.state);

        (state.phase == SyncPhase::Synced)
            .then(|| state.device.clone())
            .flatten()
    }

    /// Takes the values a `SET` of this PC answered with into the profile.
    /// Values read or sent before the push ended are not this PC's wishes and
    /// stay out. Returns whether the profile changed.
    pub fn adopt_reply(&self, entries: &[ConfigEntry]) -> bool {
        let Some(device) = self.synced_device() else {
            return false;
        };

        let values = saved_values(entries);
        let mut book = lock(&self.book);

        if !book.adopt(&device, &values) {
            return false;
        }

        self.store(&book);
        drop(book);

        self.changes.fetch_add(1, Ordering::Relaxed);
        self.emit();

        true
    }

    /// Persists the book; a failure is logged, the profile stays in memory.
    fn store(&self, book: &ProfileBook) {
        if self.dir.as_os_str().is_empty() {
            return;
        }

        if let Err(error) = book.save(&self.dir) {
            tracing::warn!(%error, "cannot save the capture profiles");
        }
    }

    fn emit(&self) {
        let notify = lock(&self.notify).clone();

        if let Some(notify) = notify {
            notify(&self.view());
        }
    }

    fn set_state(&self, device: Option<String>, phase: SyncPhase, error: Option<String>) {
        {
            let mut state = lock(&self.state);

            state.device = device;
            state.phase = phase;
            state.error = error;
        }

        self.emit();
    }

    /// The connection ended: nothing to push until the next one.
    pub fn disconnected(&self) {
        self.set_state(None, SyncPhase::Idle, None);
    }

    /// Marks the push of `device` as begun. Called before the push task runs,
    /// so that replies arriving meanwhile stay out of the profile.
    pub fn begin(&self, device: &str) {
        self.set_state(Some(device.to_owned()), SyncPhase::Syncing, None);
    }

    /// Reads the device and sends what differs from its profile; a device
    /// without one gives its values to a new profile. Returns whether the
    /// device now runs the profile.
    pub async fn sync(&self, client: &Client, device: &str) -> bool {
        let _gate = self.gate.write().await;

        // Another connection may have begun while this one waited.
        if lock(&self.state).device.as_deref() != Some(device) {
            return false;
        }

        self.set_state(Some(device.to_owned()), SyncPhase::Syncing, None);

        match self.push(client, device).await {
            Ok(()) => {
                let on_synced = lock(&self.on_synced).clone();
                if let Some(on_synced) = on_synced {
                    on_synced(device);
                }

                self.set_state(Some(device.to_owned()), SyncPhase::Synced, None);

                true
            }
            Err(error) => {
                let text = crate::config::error_text(&error);
                tracing::warn!(%error, "capture profile push failed");
                self.set_state(Some(device.to_owned()), SyncPhase::Failed, Some(text));

                false
            }
        }
    }

    async fn push(&self, client: &Client, device: &str) -> Result<(), ClientError> {
        let have = read_all(client).await?;

        let wanted = lock(&self.book)
            .devices
            .get(device)
            .map(DeviceProfile::values);

        let Some(wanted) = wanted else {
            // A device seen for the first time keeps its settings.
            let mut book = lock(&self.book);
            book.adopt(device, &have);
            self.store(&book);

            return Ok(());
        };

        let requests = push_requests(&wanted, &have);
        if requests.is_empty() {
            // Parameters a newer firmware added join the profile.
            let mut book = lock(&self.book);
            if book.adopt(device, &new_only(&wanted, &have)) {
                self.store(&book);
            }

            return Ok(());
        }

        for entries in requests {
            send_dropping_refusals(client, entries).await?;
        }

        // What the device runs now is the profile, rounded the way the
        // hardware rounds it, with refused values replaced by the device's.
        let now = read_all(client).await?;
        let mut book = lock(&self.book);
        book.adopt(device, &now);
        self.store(&book);

        Ok(())
    }

    /// Reads the values in effect, takes them into the profile, and saves
    /// them on the device as its boot defaults. Reading first means the record
    /// of what the device keeps can only be wrong towards "older".
    pub async fn save_to_device(&self, client: &Client) -> Result<(), String> {
        let _gate = self.gate.write().await;

        let Some(device) = self.synced_device() else {
            return Err("the device does not run this PC's settings yet".to_owned());
        };

        lock(&self.state).saving = true;
        self.emit();

        let result = async {
            let values = read_all(client).await?;

            client
                .configure_capture(Configure {
                    op: ConfigOp::Save,
                    entries: Vec::new(),
                })
                .await?;

            Ok::<_, ClientError>(values)
        }
        .await;

        let outcome = match result {
            Ok(values) => {
                let mut book = lock(&self.book);
                book.adopt(&device, &values);
                book.record_saved(&device, &values);
                self.store(&book);
                lock(&self.state).error = None;

                Ok(())
            }
            Err(error) => {
                let text = crate::config::error_text(&error);
                lock(&self.state).error = Some(text.clone());

                Err(text)
            }
        };

        lock(&self.state).saving = false;
        self.emit();

        outcome
    }

    /// After a change: with automatic saving on, saves once the changes have
    /// paused for [`AUTO_SAVE_DELAY`].
    pub fn schedule_auto_save(self: &Arc<Self>, client: Arc<Client>) {
        if !self.auto_save() {
            return;
        }

        let changes = self.changes.load(Ordering::Relaxed);
        let profiles = Arc::clone(self);

        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(AUTO_SAVE_DELAY).await;

            // A newer change saves later instead.
            if profiles.changes.load(Ordering::Relaxed) != changes || !profiles.auto_save() {
                return;
            }

            if profiles.view().device_copy != DeviceCopy::Same
                && let Err(error) = profiles.save_to_device(&client).await
            {
                tracing::warn!(%error, "automatic save on the device failed");
            }
        });
    }
}

/// Values only `have` holds, which a profile from an older firmware lacks.
fn new_only(wanted: &Values, have: &Values) -> Values {
    have.iter()
        .filter(|(key, _)| !wanted.contains_key(key))
        .map(|(key, value)| (*key, *value))
        .collect()
}

/// Reads every saved value of the device, one target per request: all of them
/// exceed one reply.
pub async fn read_all(client: &Client) -> Result<Values, ClientError> {
    let mut values = Values::new();

    for target in TARGETS {
        let reply = client
            .configure_capture(Configure {
                op: ConfigOp::Get,
                entries: vec![ConfigEntry::numeric(PARAM_WILDCARD, target, 0)],
            })
            .await?;

        values.extend(saved_values(&reply.entries));
    }

    Ok(values)
}

/// Sends one target's values, restarting capture around them when it runs and
/// they need it. A value the device refuses is left out and the rest sent
/// again, so one value a newer firmware no longer takes keeps none of the
/// others from arriving.
async fn send_dropping_refusals(
    client: &Client,
    mut entries: Vec<ConfigEntry>,
) -> Result<(), ClientError> {
    while !entries.is_empty() {
        let running = matches!(
            client.session().state,
            SessionState::Connected {
                capture: CaptureView::Running | CaptureView::Starting,
                ..
            }
        );
        let restart = running && entries.iter().any(|entry| needs_restart(entry.param()));

        let result = if restart {
            let outcome = client.set_capture_restarting(entries.clone()).await?;

            if let Some(Err(error)) = outcome.restart {
                tracing::warn!(%error, "capture did not restart after the profile push");
            }

            outcome.set.map(|_| ())
        } else {
            client
                .configure_capture(Configure {
                    op: ConfigOp::Set,
                    entries: entries.clone(),
                })
                .await
                .map(|_| ())
        };

        match result {
            Ok(()) => return Ok(()),
            Err(ClientError::Nack {
                reason: ReasonCode::InvalidParam | ReasonCode::Denied,
                detail,
                ..
            }) if usize::from(detail) < entries.len() => {
                let refused = entries.remove(usize::from(detail));
                tracing::warn!(
                    ?refused,
                    "the device refused a profile value; keeping its own"
                );
            }
            Err(error) => return Err(error),
        }
    }

    Ok(())
}

/// Follows the client's events: a new connection, and an AG32 restart, which
/// brings back the device's saved values, both push the profile again.
pub fn watch(client: Arc<Client>, profiles: Arc<CaptureProfiles>) {
    let mut events = client.subscribe();

    tauri::async_runtime::spawn(async move {
        let mut connected: Option<String> = None;

        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };

            let start = match event {
                ClientEvent::Session(view) => {
                    let now = match view.state {
                        SessionState::Connected { .. } | SessionState::Recovering { .. } => {
                            view.device_id
                        }
                        _ => None,
                    };

                    let start = now.is_some() && now != connected;

                    if now.is_none() && connected.is_some() {
                        profiles.disconnected();
                    }
                    connected = now;

                    start
                }
                ClientEvent::Device(DeviceEvent::Ag32Rebooted) => connected.is_some(),
                _ => false,
            };

            let Some(device) = connected.clone().filter(|_| start) else {
                continue;
            };

            // Marked at once, so replies that arrive before the push stay out.
            profiles.begin(&device);

            let client = Arc::clone(&client);
            let profiles = Arc::clone(&profiles);

            tauri::async_runtime::spawn(async move {
                // A push is a change too: with automatic saving on, the device keeps it.
                if profiles.sync(&client, &device).await
                    && profiles.view().device_copy != DeviceCopy::Same
                {
                    profiles.schedule_auto_save(client);
                }
            });
        }
    });
}
