//! Client configuration.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use codec::PipelineConfig;

/// Default PC discovery port (`CONTROL_UDP.md`, ports table).
pub const DEFAULT_DISCOVERY_PORT: u16 = 47530;

/// Default C5 control port (`CONTROL_UDP.md`, ports table).
pub const DEFAULT_CONTROL_PORT: u16 = 47531;

/// Timers and limits. The defaults follow the specification; tests shorten
/// them.
#[derive(Clone, Debug)]
pub struct Timing {
    /// Waits after each transmission of a handshake or session request. The
    /// number of transmissions equals the length; the last wait ends the
    /// attempt. Spec: 100, 200, 400, 800, 1600.
    pub retransmit_ms: Vec<u64>,

    /// Pause between automatic (re)connection attempts and between probes
    /// while idle or offline.
    pub reconnect_interval_ms: u64,

    /// Oldest `DISCOVERY` whose nonce a handshake may use. The spec allows 10 s
    /// but a C5 remembers only its last three nonces, which is about 3 s at its
    /// 1 Hz broadcast; older nonces are refreshed with a `PROBE` first.
    pub nonce_max_age_ms: u64,

    /// A discovered device unseen for this long is dropped from the list.
    pub discovery_expiry_ms: u64,

    /// How long a handshake waits for a usable `DISCOVERY` before giving up.
    pub discovery_wait_ms: u64,

    /// Interval of `Stats` events (at most 10 Hz by default).
    pub stats_interval_ms: u64,

    /// Interval of the INFO capture summary in the log while capturing.
    pub summary_interval_ms: u64,

    /// Longest time a device may be without power for capture to go on by
    /// itself afterwards. Plugging in a charger takes a second or two; a
    /// device that was off for longer was switched off.
    pub resume_max_off_ms: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            retransmit_ms: vec![100, 200, 400, 800, 1600],
            reconnect_interval_ms: 2000,
            nonce_max_age_ms: 2000,
            discovery_expiry_ms: 5000,
            discovery_wait_ms: 3000,
            stats_interval_ms: 100,
            summary_interval_ms: 10_000,
            resume_max_off_ms: 10_000,
        }
    }
}

/// Everything [`Client::start`](crate::Client::start) needs. Ports and
/// addresses are never hard-coded elsewhere.
#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// Where `DISCOVERY` is received and `PROBE` is sent from.
    pub discovery_bind: SocketAddr,

    /// Destination of broadcast `PROBE`s (the limited broadcast address and
    /// the C5 control port by default).
    pub probe_target: SocketAddr,

    /// Local address of the control socket. Port 0 picks a free port.
    pub control_bind: SocketAddr,

    /// Local address of the data socket. Port 0 picks a free port, which is
    /// announced as `data_port`.
    pub data_bind: SocketAddr,

    /// Name announced to the C5 in the handshake (truncated to 32 bytes).
    pub pc_name: String,

    /// Asks a device for encrypted data records when pairing with it; a paired
    /// device has its own stored flag. On by default; a device whose
    /// `DATA_ENCRYPTION` is off then answers plaintext and the connection is refused
    /// ([`ClientError::EncryptionNotEnabled`](crate::error::ClientError::EncryptionNotEnabled)).
    pub encrypt_data: bool,

    /// Interval between `PING`s.
    pub ping_interval_ms: u64,

    /// Missed `PONG`s in a row before the device counts as offline.
    pub offline_after_missed_pings: u32,

    /// Reorder and loss-policy tunables of the receive pipeline.
    pub pipeline: PipelineConfig,

    /// Per-stream maximum rate of frames handed to the UI. The newest frame
    /// wins; zero or a non-finite value disables the limit.
    pub frame_rate_limit_hz: f32,

    /// Directory of `devices.json`. The embedding application passes its
    /// config directory.
    pub state_dir: PathBuf,

    /// Timers and limits.
    pub timing: Timing,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            discovery_bind: (Ipv4Addr::UNSPECIFIED, DEFAULT_DISCOVERY_PORT).into(),
            probe_target: (Ipv4Addr::BROADCAST, DEFAULT_CONTROL_PORT).into(),
            control_bind: (Ipv4Addr::UNSPECIFIED, 0).into(),
            data_bind: (Ipv4Addr::UNSPECIFIED, 0).into(),
            pc_name: default_pc_name(),
            encrypt_data: true,
            ping_interval_ms: 1000,
            offline_after_missed_pings: 3,
            pipeline: PipelineConfig::default(),
            frame_rate_limit_hz: 30.0,
            state_dir: PathBuf::from("."),
            timing: Timing::default(),
        }
    }
}

/// The machine's name from the environment, or a generic fallback.
fn default_pc_name() -> String {
    ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "lunatrack-pc".to_owned())
}
