//! The capture profile: the camera and LED settings this PC keeps for each
//! device, in `capture_profiles.json` in the state directory.
//!
//! The PC is the source of truth for the capture domain. Each connection, and
//! each AG32 restart, reads the device's values and sends the ones that differ
//! from the profile, before capture can start. A device the PC has no profile
//! for gives its values to a new one, except where it runs a factory default
//! this app has its own for (the face camera's mains flicker). Every change the
//! device accepts from this PC goes into the profile, so the device's flash is
//! written only when the user asks for it ("Save to device") or turns on saving
//! automatically.
//!
//! The protocol cannot read what the device has saved, so the profile records
//! what this PC last saved there. That record is wrong only when another PC
//! saves or the device is reset to factory settings elsewhere.
//!
//! The camera test pattern is a diagnostic and not part of the profile: every
//! push turns it off, and a save leaves it out.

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

use crate::config::{FACE_CAMERA, FACE_DEFAULTS};
use crate::settings::CameraCrop;
use crate::state::lock;

/// File name inside the state directory.
const FILE_NAME: &str = "capture_profiles.json";

/// Suffix of the temporary file used for atomic saves.
const TEMP_SUFFIX: &str = ".tmp";

/// How long automatic saving waits after the last change, so a dragged slider
/// costs one flash write and not one per step.
pub const AUTO_SAVE_DELAY: Duration = Duration::from_secs(3);

/// How long a failed push waits before each new try; the last one repeats while
/// the device stays connected. It refuses settings while its AG32 starts, and
/// for about a minute after a firmware update.
const RETRY_DELAYS: [Duration; 4] = [
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
];

/// Values named by one `SAVE`, well below what one request holds.
const SAVE_CHUNK: usize = 32;

/// Cameras of the device.
const CAMERAS: u8 = 3;

/// Every target, in the order a push sends them: the global settings first,
/// since the clock and turbo mode change what the cameras' values mean.
const TARGETS: [u8; 4] = [TARGET_GLOBAL, 0, 1, 2];

/// A parameter of one target.
pub type Key = (u8, u8);

/// Values by parameter and target.
pub type Values = BTreeMap<Key, i32>;

/// The capture parameters a profile holds, with their targets: everything
/// writable except `RAW_REG`, which bypasses the parameter model, and the test
/// pattern, which nobody wants back on the next connection.
pub fn saved_keys() -> Vec<Key> {
    CAPTURE_PARAMS
        .iter()
        .filter(|def| !def.read_only && def.id != cp::RAW_REG && def.id != cp::TEST_PATTERN)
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

/// The app's own defaults for a device: those `profile` has no value for and
/// `device` still runs at the factory default. Another value there was somebody's
/// choice, and stays.
pub fn first_values(profile: &Values, device: &Values) -> Values {
    FACE_DEFAULTS
        .iter()
        .map(|&(param, value)| ((param, FACE_CAMERA), value))
        .filter(|(key, _)| {
            let factory = CAPTURE_PARAMS
                .iter()
                .find(|def| def.id == key.0)
                .map(|def| def.default);

            !profile.contains_key(key) && factory.is_some() && device.get(key).copied() == factory
        })
        .collect()
}

/// The test pattern of every camera, switched off.
fn patterns_off() -> Values {
    (0..CAMERAS)
        .map(|camera| ((cp::TEST_PATTERN, camera), 0))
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
            Ok(text) => serde_json::from_str(&text)
                .map(Self::without_test_pattern)
                .unwrap_or_else(|error| {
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

    /// Drops the test pattern, which files of the first builds hold.
    fn without_test_pattern(mut self) -> Self {
        for profile in self.devices.values_mut() {
            profile
                .values
                .retain(|stored| stored.param != cp::TEST_PATTERN);

            if let Some(saved) = &mut profile.saved {
                saved.retain(|stored| stored.param != cp::TEST_PATTERN);
            }
        }

        self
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

    /// Records that the device now keeps the profile as its boot defaults.
    pub fn record_saved(&mut self, device: &str) {
        let profile = self.devices.entry(device.to_owned()).or_default();

        profile.saved = Some(profile.values.clone());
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

    /// The push failed; `error` says why. It is tried again by itself.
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

    /// Counts the pushes begun, so the retries of an older one stop.
    round: u64,

    /// The crops in effect are the connected device's, which they are once its
    /// first push has ended. Before that they may be another device's.
    crops_in_effect: bool,
}

/// A function that tells the UI about the profile.
pub type Notify = Arc<dyn Fn(&ProfileView) + Send + Sync>;

/// A function run when a push of a device has ended, whether it worked or not,
/// before the UI hears of it.
pub type OnPushed = Arc<dyn Fn(&str) + Send + Sync>;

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
    on_pushed: Mutex<Option<OnPushed>>,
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
                round: 0,
                crops_in_effect: false,
            }),
            gate: RwLock::new(()),
            changes: AtomicU64::new(0),
            notify: Mutex::new(None),
            on_pushed: Mutex::new(None),
        }
    }

    /// Sets what runs when a push has ended: bringing the device's crops into
    /// effect, so the UI reads them when it hears of the push. The crops live on
    /// this PC, so a push that failed does not hold them back.
    pub fn set_on_pushed(&self, on_pushed: OnPushed) {
        *lock(&self.on_pushed) = Some(on_pushed);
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

    /// Keeps `crops` for the connected device, once the crops in effect are its.
    pub fn set_crops(&self, crops: [CameraCrop; 3]) {
        let device = {
            let state = lock(&self.state);

            state
                .crops_in_effect
                .then(|| state.device.clone())
                .flatten()
        };

        if let Some(device) = device {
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

    /// Takes the values a `SET` of this PC answered with into the profile. The
    /// user changed them, so they count before the push and after a failed one
    /// too: the next push then sends them instead of undoing them. Returns
    /// whether the profile changed.
    pub fn adopt_reply(&self, entries: &[ConfigEntry]) -> bool {
        let Some(device) = lock(&self.state).device.clone() else {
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

    /// Ends a push of the connected device.
    fn finish(&self, phase: SyncPhase, error: Option<String>) {
        {
            let mut state = lock(&self.state);

            state.phase = phase;
            state.error = error;
            state.crops_in_effect = true;
        }

        self.emit();
    }

    /// The connection ended: nothing to push until the next one.
    pub fn disconnected(&self) {
        {
            let mut state = lock(&self.state);

            state.device = None;
            state.phase = SyncPhase::Idle;
            state.error = None;
            state.crops_in_effect = false;
        }

        self.emit();
    }

    /// Marks a push of `device` as begun, before it waits for its turn. Returns
    /// its round, which its retries belong to.
    pub fn begin(&self, device: &str) -> u64 {
        let round = {
            let mut state = lock(&self.state);

            if state.device.as_deref() != Some(device) {
                state.device = Some(device.to_owned());
                state.crops_in_effect = false;
            }

            state.phase = SyncPhase::Syncing;
            state.error = None;
            state.round += 1;

            state.round
        };

        self.emit();

        round
    }

    /// Runs the push that [`Self::begin`] marked as `round`. One that fails is
    /// tried again in the background until it works, the device disconnects or
    /// another push begins. Returns whether the first try worked.
    pub async fn push_begun(
        self: &Arc<Self>,
        client: &Arc<Client>,
        device: &str,
        round: u64,
    ) -> bool {
        if self.sync(client, device).await {
            self.after_push(client).await;

            return true;
        }

        let profiles = Arc::clone(self);
        let client = Arc::clone(client);
        let device = device.to_owned();

        tauri::async_runtime::spawn(async move {
            let last = RETRY_DELAYS[RETRY_DELAYS.len() - 1];

            for delay in RETRY_DELAYS.into_iter().chain(std::iter::repeat(last)) {
                tokio::time::sleep(delay).await;

                if !profiles.may_retry(&device, round) {
                    return;
                }

                if profiles.sync(&client, &device).await {
                    profiles.after_push(&client).await;

                    return;
                }
            }
        });

        false
    }

    /// Whether the failed push of `round` is still the one to repeat.
    fn may_retry(&self, device: &str, round: u64) -> bool {
        self.round_of(device) == Some(round) && lock(&self.state).phase == SyncPhase::Failed
    }

    /// The round of the last push begun, while `device` is the connected one.
    fn round_of(&self, device: &str) -> Option<u64> {
        let state = lock(&self.state);

        (state.device.as_deref() == Some(device)).then_some(state.round)
    }

    /// What follows a push that worked. The device has its settings and its
    /// AG32 is up, so capture that a short loss of power ended can go on.
    async fn after_push(self: &Arc<Self>, client: &Arc<Client>) {
        self.save_after_push(client);

        let _gate = self.gate.read().await;
        if let Err(error) = client.resume_capture().await {
            tracing::warn!(%error, "capture did not go on after the loss of power");
        }
    }

    /// A push may change what the device should keep: with automatic saving on,
    /// it is saved there.
    fn save_after_push(self: &Arc<Self>, client: &Arc<Client>) {
        if self.view().device_copy != DeviceCopy::Same {
            self.schedule_auto_save(Arc::clone(client));
        }
    }

    /// Reads the device and sends what differs from its profile; a device
    /// without one gives its values to a new profile, apart from
    /// [`first_values`]. Returns whether the device now runs the profile.
    ///
    /// The phase stays as it is meanwhile, so a retry in the background does not
    /// make the UI flicker.
    pub async fn sync(&self, client: &Client, device: &str) -> bool {
        let _gate = self.gate.write().await;

        // Another connection may have begun while this one waited.
        let Some(round) = self.round_of(device) else {
            return false;
        };

        let result = self.push(client, device, &patterns_off()).await;

        // The connection may have ended during the push, or the AG32 restarted:
        // the push begun for that waits at the gate and has the say.
        if self.round_of(device) != Some(round) {
            return false;
        }

        let on_pushed = lock(&self.on_pushed).clone();
        if let Some(on_pushed) = on_pushed {
            on_pushed(device);
        }

        match result {
            Ok(_) => {
                self.finish(SyncPhase::Synced, None);

                true
            }
            Err(error) => {
                tracing::warn!(%error, "capture profile push failed");
                self.finish(SyncPhase::Failed, Some(crate::config::error_text(&error)));

                false
            }
        }
    }

    /// Sends what differs from the profile of `device`, and `extra` values that
    /// are not part of it. Returns the device's values from before.
    ///
    /// The profile keeps what this PC wants, not what the device made of it: the
    /// device limits a manual exposure to the frame length in effect, and taking
    /// that would lose the user's value once turbo mode is off again.
    async fn push(
        &self,
        client: &Client,
        device: &str,
        extra: &Values,
    ) -> Result<Values, ClientError> {
        let have = read_all(client).await?;

        // A device seen for the first time keeps its settings, apart from the
        // factory defaults this app has its own for.
        let mut wanted = lock(&self.book)
            .devices
            .get(device)
            .map(DeviceProfile::values)
            .unwrap_or_default();
        let first = first_values(&wanted, &have);
        wanted.extend(&first);
        wanted.extend(extra);

        let mut refused = Vec::new();
        for entries in push_requests(&wanted, &have) {
            refused.extend(send_dropping_refusals(client, entries).await?);
        }

        // A refused value gives way to the device's own, and parameters the
        // profile lacks join it: all of a new device's, or a newer firmware's.
        let mut taken = if refused.is_empty() {
            have.clone()
        } else {
            read_all(client).await?
        };
        taken.retain(|key, _| {
            key.0 != cp::TEST_PATTERN && (refused.contains(key) || !wanted.contains_key(key))
        });
        taken.extend(first.into_iter().filter(|(key, _)| !refused.contains(key)));

        let mut book = lock(&self.book);
        if book.adopt(device, &taken) {
            self.store(&book);
        }

        Ok(have)
    }

    /// Saves the profile on the device as its boot defaults, once the device is
    /// sure to run it.
    pub async fn save_to_device(&self, client: &Client) -> Result<(), String> {
        let _gate = self.gate.write().await;

        let Some(device) = self.synced_device() else {
            return Err("the device does not run this PC's settings yet".to_owned());
        };

        lock(&self.state).saving = true;
        self.emit();

        let result = async {
            let have = self.push(client, &device, &Values::new()).await?;

            for entries in save_requests(&have) {
                client
                    .configure_capture(Configure {
                        op: ConfigOp::Save,
                        entries,
                    })
                    .await?;
            }

            Ok::<_, ClientError>(())
        }
        .await;

        let outcome = match result {
            Ok(()) => {
                let mut book = lock(&self.book);
                book.record_saved(&device);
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

/// The `SAVE` requests for a device that runs `have`: one for everything in
/// effect, or, while a camera shows its test pattern, the profile's values by
/// name, so the pattern does not become a boot default.
fn save_requests(have: &Values) -> Vec<Vec<ConfigEntry>> {
    let pattern_on = have
        .iter()
        .any(|(key, value)| key.0 == cp::TEST_PATTERN && *value != 0);

    if !pattern_on {
        return vec![Vec::new()];
    }

    let named: Vec<ConfigEntry> = have
        .keys()
        .filter(|key| key.0 != cp::TEST_PATTERN)
        .map(|&(param, target)| ConfigEntry::numeric(param, target, 0))
        .collect();

    named.chunks(SAVE_CHUNK).map(<[_]>::to_vec).collect()
}

/// Reads every value of the device that a profile holds, and the test patterns,
/// one target per request: all of them exceed one reply.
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
        values.extend(reply.entries.iter().filter_map(|entry| match entry {
            ConfigEntry::Numeric {
                param: cp::TEST_PATTERN,
                target,
                value,
            } => Some(((cp::TEST_PATTERN, *target), *value)),
            _ => None,
        }));
    }

    Ok(values)
}

/// Sends one target's values, restarting capture around them when it runs and
/// they need it. A value the device refuses is left out and the rest sent
/// again, so one value a newer firmware no longer takes keeps none of the
/// others from arriving. Returns what the device refused.
async fn send_dropping_refusals(
    client: &Client,
    mut entries: Vec<ConfigEntry>,
) -> Result<Vec<Key>, ClientError> {
    let mut dropped = Vec::new();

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
            Ok(()) => break,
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

                if let ConfigEntry::Numeric { param, target, .. } = refused {
                    dropped.push((param, target));
                }
            }
            Err(error) => return Err(error),
        }
    }

    Ok(dropped)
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

            // Marked at once, so changes that arrive before the push are kept.
            let round = profiles.begin(&device);

            let client = Arc::clone(&client);
            let profiles = Arc::clone(&profiles);

            tauri::async_runtime::spawn(async move {
                profiles.push_begun(&client, &device, round).await;
            });
        }
    });
}
