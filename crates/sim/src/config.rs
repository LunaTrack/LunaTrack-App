//! Simulator configuration, fault injection settings and errors.

use std::fmt;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::Arc;

use protocol::{DeviceId, KeyError, MAX_NAME_BYTES};
use rand::rngs::StdRng;
use rand::{Rng, RngExt};

/// Default PC discovery port (`CONTROL_UDP.md`, ports table).
pub const DEFAULT_DISCOVERY_PORT: u16 = 47530;

/// Default C5 control port (`CONTROL_UDP.md`, ports table).
pub const DEFAULT_CONTROL_PORT: u16 = 47531;

/// Device id used when none is configured: ASCII `SIM` followed by fixed bytes.
pub const DEFAULT_DEVICE_ID: DeviceId = DeviceId([b'S', b'I', b'M', 0xC5, 0x00, 0x00, 0x00, 0x01]);

/// Key of [`SimConfig::default`]. It is public and meant for tests only; a real
/// run should use a key from [`generate_key`].
pub const DEFAULT_TEST_KEY: &str = "SIMTESTKEYABCDEFGHJKMNPQRS";

/// Firmware identity the simulated C5 reports until an update replaces it.
pub const DEFAULT_FIRMWARE: &str = "sim-0.1.0.00000000";

/// Alphabet of generated keys (RFC 4648 base32, 5 bits per character).
const KEY_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Characters in a generated key: 26 x 5 bits = 130 bits of entropy.
const KEY_CHARS: usize = 26;

/// Simulator failures.
#[derive(Debug, thiserror::Error)]
pub enum SimError {
    /// The device key length is outside 16..=63 bytes.
    #[error("invalid device key: {0}")]
    Key(#[from] KeyError),

    /// A configuration value is out of range.
    #[error("invalid configuration: {0}")]
    Config(&'static str),

    /// A socket could not be created or bound.
    #[error("socket error: {0}")]
    Socket(#[source] std::io::Error),

    /// The session store file could not be read or parsed.
    #[error("session store {path}: {reason}")]
    Store {
        /// File that failed.
        path: String,
        /// What went wrong.
        reason: String,
    },

    /// A worker thread could not be started.
    #[error("cannot start thread: {0}")]
    Thread(#[source] std::io::Error),
}

/// Sink for one-line event messages (handshakes, epochs, connection ends).
#[derive(Clone)]
pub struct LogSink(pub Arc<dyn Fn(&str) + Send + Sync>);

impl fmt::Debug for LogSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LogSink(..)")
    }
}

/// Fault injection settings. Every rate is a probability in `0.0..=1.0`.
///
/// Data faults are applied per record, in this order: drop, payload bit flip,
/// CRC corruption, then duplication or reordering.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaultConfig {
    /// Probability that a record is not sent.
    pub drop_rate: f64,

    /// Probability that a record is sent twice.
    pub duplicate_rate: f64,

    /// Probability that a record is held back and sent after the next record
    /// of the same stream (a swap of two neighbours).
    pub reorder_rate: f64,

    /// Probability that one payload bit is flipped without fixing the CRC, so
    /// the receiver discards the record.
    pub crc_corrupt_rate: f64,

    /// Probability that one payload bit is flipped and the CRC is recomputed,
    /// so the record passes the CRC check with wrong content.
    pub bit_flip_rate: f64,

    /// Probability that a control response is not sent. The response is still
    /// cached, so a retransmission is answered.
    pub drop_control_reply_rate: f64,

    /// Ignore every control packet, so the PC sees the device go offline.
    pub silent: bool,
}

impl FaultConfig {
    /// Copy with every rate clamped to `0.0..=1.0` (NaN becomes 0).
    pub(crate) fn sanitized(self) -> Self {
        let clamp = |rate: f64| {
            if rate.is_nan() {
                0.0
            } else {
                rate.clamp(0.0, 1.0)
            }
        };

        Self {
            drop_rate: clamp(self.drop_rate),
            duplicate_rate: clamp(self.duplicate_rate),
            reorder_rate: clamp(self.reorder_rate),
            crc_corrupt_rate: clamp(self.crc_corrupt_rate),
            bit_flip_rate: clamp(self.bit_flip_rate),
            drop_control_reply_rate: clamp(self.drop_control_reply_rate),
            silent: self.silent,
        }
    }
}

/// Rolls a deterministic die: true with probability `rate` (already sanitized).
pub(crate) fn chance(rng: &mut StdRng, rate: f64) -> bool {
    rate > 0.0 && rng.random_bool(rate)
}

/// How the simulated C5 judges the self-test of an updated image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// The new image passes its self-test and becomes the running identity.
    #[default]
    Confirm,

    /// The self-test fails with a capture regression and the old identity stays.
    Rollback,
}

/// How a simulated camera behaves, as the AG32 of the device sees it.
///
/// A camera that streams nothing is left out of capture: its `STATUS` byte
/// carries the fault bit, and no record of its stream is ever sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraBehavior {
    /// Streams frames.
    #[default]
    Working,

    /// Failed its bring-up at boot: faulted from the start, absent and not
    /// configured. The device tells nobody, since that was before any PC
    /// connected, so the PC only learns it from `STATUS`.
    BringUpFailed,

    /// Sends no data, like a camera with a loose cable. It reads present and
    /// configured until the AG32 notices during capture (after 500 ms), leaves
    /// it out and sends `CAMERA_RECONNECT`. When it is still silent after
    /// [`SimConfig::reconnect_ms`], it is faulted with `NO_FRAMES` (fault 5) and
    /// `CAMERA_FAULT` is sent. It comes back once
    /// [`set_camera`](crate::SimHandle::set_camera) makes it work again.
    NoFrames,
}

/// Everything the simulator needs to start.
#[derive(Clone, Debug)]
pub struct SimConfig {
    /// Device key (16..=63 bytes).
    pub key: String,

    /// Stable device id announced in `DISCOVERY`.
    pub device_id: DeviceId,

    /// Device name announced in `DISCOVERY` (at most 32 bytes).
    pub name: String,

    /// Control socket address. Port 0 picks a free port.
    pub control_bind: SocketAddr,

    /// Where `DISCOVERY` is sent while idle (the PC discovery port).
    pub discovery_target: SocketAddr,

    /// Time between two `DISCOVERY` sends while idle.
    pub discovery_interval_ms: u64,

    /// Session store file; `None` keeps sessions in memory only.
    pub session_store: Option<PathBuf>,

    /// Frames per second of every camera, overriding the rate the camera's
    /// timing gives. `None` follows each camera's `FRAME_RATE`.
    pub fps: Option<f32>,

    /// How each of the three cameras behaves.
    pub cameras: [CameraBehavior; 3],

    /// How long the AG32 tries to reconnect a silent camera before it faults
    /// it. The device takes about 2.5 s for an unplugged camera and 9 s for one
    /// that answers but sends nothing.
    pub reconnect_ms: u64,

    /// Simulated AG32 latency of START/STOP/RESTART.
    pub command_delay_ms: u64,

    /// Connection ends after this long without a verified session packet.
    pub idle_timeout_ms: u64,

    /// Boot value of the device setting `DATA_ENCRYPTION`: 0 off, 1 allowed,
    /// 2 required. A factory reset returns it to the specification default 1.
    pub data_encryption: u8,

    /// How long the simulator stays silent after `ENTER_SETUP` or
    /// `FACTORY_RESET` (no `DISCOVERY`, no `PROBE` answers), standing in for
    /// the setup-mode boot.
    pub setup_silence_ms: u64,

    /// How long an updated image runs its self-test after `REBOOT`.
    pub self_test_ms: u64,

    /// What the self-test of an updated image decides.
    pub update_outcome: UpdateOutcome,

    /// Initial fault injection.
    pub faults: FaultConfig,

    /// Seed of the deterministic fault RNG. Secrets never use it.
    pub seed: u64,

    /// Optional sink for event lines.
    pub log: Option<LogSink>,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            key: DEFAULT_TEST_KEY.to_owned(),
            device_id: DEFAULT_DEVICE_ID,
            name: "lunatrack-sim".to_owned(),
            control_bind: SocketAddr::V4(SocketAddrV4::new(
                Ipv4Addr::UNSPECIFIED,
                DEFAULT_CONTROL_PORT,
            )),
            discovery_target: SocketAddr::V4(SocketAddrV4::new(
                Ipv4Addr::BROADCAST,
                DEFAULT_DISCOVERY_PORT,
            )),
            discovery_interval_ms: 1000,
            session_store: None,
            fps: None,
            cameras: [CameraBehavior::default(); 3],
            reconnect_ms: 2500,
            command_delay_ms: 30,
            idle_timeout_ms: 5000,
            data_encryption: 1,
            setup_silence_ms: 3000,
            self_test_ms: 1000,
            update_outcome: UpdateOutcome::default(),
            faults: FaultConfig::default(),
            seed: 1,
            log: None,
        }
    }
}

impl SimConfig {
    /// Checks every value that `spawn` relies on.
    pub(crate) fn validate(&self) -> Result<(), SimError> {
        protocol::validate_device_key(self.key.as_bytes())?;

        if self.name.len() > MAX_NAME_BYTES {
            return Err(SimError::Config("name is longer than 32 bytes"));
        }
        if let Some(fps) = self.fps
            && !(fps.is_finite() && fps > 0.0 && fps <= 1000.0)
        {
            return Err(SimError::Config("fps must be in (0, 1000]"));
        }
        if self.discovery_interval_ms == 0 {
            return Err(SimError::Config("discovery interval must be nonzero"));
        }
        if self.idle_timeout_ms == 0 {
            return Err(SimError::Config("idle timeout must be nonzero"));
        }
        if self.data_encryption > 2 {
            return Err(SimError::Config("data encryption policy must be 0, 1 or 2"));
        }

        Ok(())
    }
}

/// Generates a fresh device key: 26 base32 characters (130 bits) drawn from the
/// OS-seeded CSPRNG.
pub fn generate_key() -> String {
    let mut rng = rand::rng();

    (0..KEY_CHARS)
        .map(|_| char::from(KEY_ALPHABET[rng.random_range(0..KEY_ALPHABET.len())]))
        .collect()
}

/// Parses a device id written as 16 hexadecimal digits.
pub fn parse_device_id(text: &str) -> Result<DeviceId, SimError> {
    crate::store::decode_hex8(text)
        .map(DeviceId)
        .ok_or(SimError::Config("device id must be 16 hexadecimal digits"))
}

/// Fills `buf` from the OS-seeded CSPRNG.
pub(crate) fn secure_fill(buf: &mut [u8]) {
    rand::rng().fill_bytes(buf);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Property: generated keys are 26 base32 characters, differ between calls
    // and satisfy the protocol key-length rule.
    #[test]
    fn generated_keys_are_valid_and_unique() {
        let a = generate_key();
        let b = generate_key();

        assert_eq!(a.len(), 26);
        assert!(a.bytes().all(|c| KEY_ALPHABET.contains(&c)));
        assert_ne!(a, b);
        assert!(protocol::validate_device_key(a.as_bytes()).is_ok());
    }

    // Property: out-of-range fault rates are clamped and NaN becomes zero.
    #[test]
    fn fault_rates_are_sanitized() {
        let faults = FaultConfig {
            drop_rate: 2.0,
            duplicate_rate: -1.0,
            reorder_rate: f64::NAN,
            ..FaultConfig::default()
        }
        .sanitized();

        assert_eq!(faults.drop_rate, 1.0);
        assert_eq!(faults.duplicate_rate, 0.0);
        assert_eq!(faults.reorder_rate, 0.0);
    }
}
