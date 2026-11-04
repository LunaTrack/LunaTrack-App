//! Persisted list of paired devices.
//!
//! The file `devices.json` in the state directory holds, per device, the
//! session id and the session key, never the device key. **The session key is
//! stored in plaintext**; anyone who can read the file can resume the session.
//! Moving it into the OS keychain is a possible later step.
//!
//! Writes go to a temporary file that is renamed over the target, so a crash
//! never leaves a half-written registry.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use protocol::{DeviceId, SessionId, SessionKey};
use serde::{Deserialize, Serialize};

use crate::error::ClientError;
use crate::util::{from_hex, to_hex};

/// File name inside the state directory.
const FILE_NAME: &str = "devices.json";

/// Suffix of the temporary file used for atomic replacement.
const TEMP_SUFFIX: &str = ".tmp";

/// Format version written to the file.
const FORMAT_VERSION: u32 = 1;

/// Hex form of a device id, as used in views and files.
pub fn format_device_id(id: &DeviceId) -> String {
    to_hex(&id.0)
}

/// Parses the 16-digit hex form of a device id.
pub fn parse_device_id(text: &str) -> Option<DeviceId> {
    from_hex::<8>(text.trim()).map(DeviceId)
}

/// Hex form of a session id, as used in views.
pub fn format_session_id(id: &SessionId) -> String {
    to_hex(&id.0)
}

/// Parses the 16-digit hex form of a session id.
pub fn parse_session_id(text: &str) -> Option<SessionId> {
    from_hex::<8>(text.trim()).map(SessionId)
}

/// A paired device.
#[derive(Clone, Debug)]
pub struct KnownDevice {
    /// Stable device id.
    pub device_id: DeviceId,

    /// Name the device announced last.
    pub name: String,

    /// Session issued by the device at pairing.
    pub session_id: SessionId,

    /// Key derived from the device key and the session id.
    pub session_key: SessionKey,

    /// Control address the device was last reached at.
    pub last_addr: Option<SocketAddr>,

    /// Wall-clock time of the last successful connection.
    pub last_seen_unix_ms: u64,

    /// Whether the client connects by itself when the device shows up.
    pub auto_connect: bool,

    /// Whether this PC asks the device for encrypted data records and refuses
    /// a connection that comes up plaintext. A downgrade therefore also needs
    /// a deliberate change here.
    pub encrypt_data: bool,
}

/// One device as written to disk.
#[derive(Serialize, Deserialize)]
struct StoredDevice {
    device_id: String,
    name: String,
    session_id: String,
    session_key: String,
    last_addr: Option<String>,
    last_seen_unix_ms: u64,
    #[serde(default = "default_true")]
    auto_connect: bool,
    #[serde(default = "default_true")]
    encrypt_data: bool,
}

/// The file as written to disk.
#[derive(Serialize, Deserialize)]
struct StoredFile {
    version: u32,
    devices: Vec<StoredDevice>,
}

/// Serde default for `auto_connect` and `encrypt_data`.
fn default_true() -> bool {
    true
}

impl StoredDevice {
    /// Reads one entry; `None` if any field is malformed.
    fn into_known(self) -> Option<KnownDevice> {
        Some(KnownDevice {
            device_id: DeviceId(from_hex::<8>(&self.device_id)?),
            name: self.name,
            session_id: SessionId(from_hex::<8>(&self.session_id)?),
            session_key: SessionKey::from_bytes(from_hex::<32>(&self.session_key)?),
            last_addr: self.last_addr.and_then(|a| a.parse().ok()),
            last_seen_unix_ms: self.last_seen_unix_ms,
            auto_connect: self.auto_connect,
            encrypt_data: self.encrypt_data,
        })
    }

    /// Writes one entry.
    fn from_known(device: &KnownDevice) -> Self {
        Self {
            device_id: to_hex(&device.device_id.0),
            name: device.name.clone(),
            session_id: to_hex(&device.session_id.0),
            session_key: to_hex(device.session_key.as_bytes()),
            last_addr: device.last_addr.map(|a| a.to_string()),
            last_seen_unix_ms: device.last_seen_unix_ms,
            auto_connect: device.auto_connect,
            encrypt_data: device.encrypt_data,
        }
    }
}

/// The set of paired devices and its file.
#[derive(Debug)]
pub struct Registry {
    path: PathBuf,
    devices: Vec<KnownDevice>,
}

impl Registry {
    /// Loads `devices.json` from `state_dir`. A missing file is an empty
    /// registry. A damaged file is an error, and it is left untouched so the
    /// stored sessions are not silently destroyed.
    pub fn open(state_dir: &Path) -> Result<Self, ClientError> {
        let path = state_dir.join(FILE_NAME);

        let text = match fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(registry_error(&path, e)),
        };

        let mut devices: Vec<KnownDevice> = Vec::new();
        if let Some(text) = text {
            let file: StoredFile =
                serde_json::from_str(&text).map_err(|e| registry_error(&path, e))?;

            for stored in file.devices {
                let device = stored
                    .into_known()
                    .ok_or_else(|| registry_error(&path, "malformed device entry"))?;

                // A repeated id keeps its last entry.
                devices.retain(|d| d.device_id != device.device_id);
                devices.push(device);
            }
        }

        tracing::info!(devices = devices.len(), "registry loaded");

        Ok(Self { path, devices })
    }

    /// All paired devices.
    pub fn devices(&self) -> &[KnownDevice] {
        &self.devices
    }

    /// The paired device `id`, if any.
    pub fn get(&self, id: &DeviceId) -> Option<&KnownDevice> {
        self.devices.iter().find(|d| d.device_id == *id)
    }

    /// Adds or replaces a device and saves. The change stays in memory even if
    /// saving fails, so the session remains usable until the app exits.
    pub fn upsert(&mut self, device: KnownDevice) -> Result<(), ClientError> {
        self.devices.retain(|d| d.device_id != device.device_id);
        self.devices.push(device);

        self.save()
    }

    /// Removes a device and saves. Returns whether it was present.
    pub fn remove(&mut self, id: &DeviceId) -> Result<bool, ClientError> {
        let before = self.devices.len();
        self.devices.retain(|d| d.device_id != *id);

        if self.devices.len() == before {
            return Ok(false);
        }

        self.save().map(|()| true)
    }

    /// Changes the auto-connect flag of a device and saves.
    pub fn set_auto_connect(&mut self, id: &DeviceId, enabled: bool) -> Result<(), ClientError> {
        let device = self
            .devices
            .iter_mut()
            .find(|d| d.device_id == *id)
            .ok_or(ClientError::UnknownDevice)?;
        device.auto_connect = enabled;

        self.save()
    }

    /// Changes whether this PC requires encryption from a device and saves.
    pub fn set_encrypt_data(&mut self, id: &DeviceId, required: bool) -> Result<(), ClientError> {
        let device = self
            .devices
            .iter_mut()
            .find(|d| d.device_id == *id)
            .ok_or(ClientError::UnknownDevice)?;
        device.encrypt_data = required;

        self.save()
    }

    /// Writes the registry atomically: temporary file, then rename.
    fn save(&self) -> Result<(), ClientError> {
        let file = StoredFile {
            version: FORMAT_VERSION,
            devices: self.devices.iter().map(StoredDevice::from_known).collect(),
        };
        let text =
            serde_json::to_string_pretty(&file).map_err(|e| registry_error(&self.path, e))?;

        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| registry_error(&self.path, e))?;
        }

        let mut temp = self.path.clone().into_os_string();
        temp.push(TEMP_SUFFIX);
        let temp = PathBuf::from(temp);

        let written = fs::write(&temp, text).and_then(|()| fs::rename(&temp, &self.path));
        if let Err(e) = written {
            // Do not leave the temporary file behind.
            let _ = fs::remove_file(&temp);

            tracing::warn!(error = %e, "registry could not be saved");

            return Err(registry_error(&self.path, e));
        }

        tracing::info!(devices = self.devices.len(), "registry saved");

        Ok(())
    }
}

/// Builds a registry error that names the file.
fn registry_error(path: &Path, reason: impl std::fmt::Display) -> ClientError {
    let name = path
        .file_name()
        .map_or_else(|| FILE_NAME.into(), |n| n.to_string_lossy());

    ClientError::Registry(format!("{name}: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unique scratch directory under the OS temp directory.
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lunatrack-client-registry-{tag}-{}-{}",
            std::process::id(),
            crate::util::unix_ms()
        ));
        let _ = fs::remove_dir_all(&dir);

        dir
    }

    /// A device with recognizable field values.
    fn device(n: u8) -> KnownDevice {
        KnownDevice {
            device_id: DeviceId([n; 8]),
            name: format!("dev{n}"),
            session_id: SessionId([n + 1; 8]),
            session_key: SessionKey::from_bytes([n + 2; 32]),
            last_addr: Some(([127, 0, 0, n], 47531).into()),
            last_seen_unix_ms: 1000 + u64::from(n),
            auto_connect: n % 2 == 0,
            encrypt_data: n % 2 != 0,
        }
    }

    #[test]
    fn saved_devices_load_back_and_leave_no_temp_file() {
        // Property: what is saved is what is loaded, and the atomic write
        // leaves only the final file behind.
        let dir = scratch("roundtrip");
        let mut registry = Registry::open(&dir).expect("open empty");
        registry.upsert(device(1)).expect("save");
        registry.upsert(device(2)).expect("save");

        let reopened = Registry::open(&dir).expect("reopen");

        let loaded = reopened.get(&DeviceId([2; 8])).expect("device 2");
        assert_eq!(loaded.name, "dev2");
        assert_eq!(loaded.session_key.as_bytes(), &[4u8; 32]);
        assert_eq!(loaded.last_addr, Some(([127, 0, 0, 2], 47531).into()));
        assert!(loaded.auto_connect);
        assert!(!loaded.encrypt_data);
        assert!(
            reopened
                .get(&DeviceId([1; 8]))
                .expect("device 1")
                .encrypt_data
        );
        assert_eq!(reopened.devices().len(), 2);
        assert!(!dir.join("devices.json.tmp").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_file_is_an_error_and_stays_untouched() {
        // Property: a corrupt registry is reported, never overwritten.
        let dir = scratch("corrupt");
        fs::create_dir_all(&dir).expect("create dir");
        fs::write(dir.join("devices.json"), "{ not json").expect("write");

        let result = Registry::open(&dir);

        assert!(matches!(result, Err(ClientError::Registry(_))));
        assert_eq!(
            fs::read_to_string(dir.join("devices.json")).expect("read"),
            "{ not json"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_deletes_the_entry_on_disk() {
        // Property: forgetting a device persists.
        let dir = scratch("remove");
        let mut registry = Registry::open(&dir).expect("open");
        registry.upsert(device(1)).expect("save");

        assert!(registry.remove(&DeviceId([1; 8])).expect("remove"));
        assert!(!registry.remove(&DeviceId([1; 8])).expect("remove again"));

        assert!(Registry::open(&dir).expect("reopen").devices().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_encryption_flag_survives_a_reload_and_defaults_to_required() {
        // Property: a file from before the flag requires encryption, and a
        // change to the flag persists.
        let dir = scratch("encrypt");
        fs::create_dir_all(&dir).expect("create dir");

        let id = "01".repeat(8);
        let (session, key) = ("02".repeat(8), "03".repeat(32));
        let file = format!(
            r#"{{"version":1,"devices":[{{"device_id":"{id}","name":"old","session_id":"{session}","session_key":"{key}","last_addr":null,"last_seen_unix_ms":1}}]}}"#
        );
        fs::write(dir.join("devices.json"), file).expect("write");

        let mut registry = Registry::open(&dir).expect("open");
        let device = DeviceId([1; 8]);
        assert!(registry.get(&device).expect("device").encrypt_data);

        registry.set_encrypt_data(&device, false).expect("save");

        let reopened = Registry::open(&dir).expect("reopen");
        assert!(!reopened.get(&device).expect("device").encrypt_data);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_id_hex_round_trips() {
        // Property: format and parse are inverses; bad text is rejected.
        let id = SessionId([0xAB; 8]);

        assert_eq!(parse_session_id(&format_session_id(&id)), Some(id));
        assert_eq!(parse_session_id("abab"), None);
    }

    #[test]
    fn device_id_hex_round_trips() {
        // Property: format and parse are inverses; bad text is rejected.
        let id = DeviceId([0x53, 0x49, 0x4d, 0xc5, 0, 0, 0, 1]);

        assert_eq!(format_device_id(&id), "53494dc500000001");
        assert_eq!(parse_device_id("53494DC500000001"), Some(id));
        assert_eq!(parse_device_id("53494dc5"), None);
        assert_eq!(parse_device_id("zz494dc500000001"), None);
    }
}
