//! The UI-facing surface: serde-friendly snapshots and the event enum.
//!
//! Everything here serializes with camelCase field names so a UI layer can
//! forward the values unchanged. Frames travel separately, as raw pixels, over
//! the channel from [`Client::take_frame_receiver`](crate::Client::take_frame_receiver).

use std::fmt;

use codec::FRAME_PIXELS;
use protocol::CaptureState;
use serde::Serialize;

/// One event for subscribers of [`Client::subscribe`](crate::Client::subscribe).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum ClientEvent {
    /// The device list changed.
    Devices(Vec<DeviceView>),

    /// The session state changed.
    Session(SessionView),

    /// Periodic counters (at most 10 Hz).
    Stats(StatsView),

    /// A log line.
    Log(LogLine),
}

/// A device as the UI sees it: discovered, paired or both.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    /// Device id as 16 hex digits.
    pub device_id: String,

    /// Name announced by the device (or stored at pairing).
    pub name: String,

    /// Control address, as last heard or stored.
    pub addr: Option<String>,

    /// Heard on the network recently.
    pub discovered: bool,

    /// The device currently serves a PC (this one or another).
    pub active: bool,

    /// A session is stored for the device.
    pub paired: bool,

    /// This client is connected to the device.
    pub connected: bool,

    /// The device refused the stored session; its key is needed again.
    pub needs_pairing: bool,

    /// The PC holding the device, as its `IN_USE` refusal named it (not
    /// authenticated); only while the device still reports a connection.
    pub in_use_by: Option<String>,

    /// Whether the client connects by itself when the device shows up.
    pub auto_connect: bool,

    /// Wall-clock time of the last discovery or connection, in Unix ms.
    pub last_seen_unix_ms: Option<u64>,
}

/// Capture state of the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptureView {
    /// Not capturing.
    Stopped,
    /// Capture is starting.
    Starting,
    /// Capturing.
    Running,
    /// Capture is stopping.
    Stopping,
    /// The device reports a fault.
    Fault,
}

impl From<CaptureState> for CaptureView {
    fn from(state: CaptureState) -> Self {
        match state {
            CaptureState::Stopped => Self::Stopped,
            CaptureState::Starting => Self::Starting,
            CaptureState::Running => Self::Running,
            CaptureState::Stopping => Self::Stopping,
            CaptureState::Fault => Self::Fault,
        }
    }
}

/// State of the session with the single active device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SessionState {
    /// No device is discovered or connected.
    Idle,

    /// Devices are visible but none is connected.
    Discovered,

    /// A key handshake is in progress.
    Pairing,

    /// A session handshake is in progress.
    Connecting,

    /// Connected. `epoch` is the epoch the receiver is decoding, if capturing.
    Connected {
        /// Capture state last reported by the device.
        capture: CaptureView,
        /// Epoch being decoded.
        epoch: Option<u16>,
    },

    /// The loss monitor asked for a restart; waiting for the new epoch.
    Recovering {
        /// Why the restart was requested.
        reason: String,
    },

    /// The device stopped answering; reconnecting.
    Offline,

    /// The device ended the connection for another holder: another PC took it
    /// over (`by` names it, unverified), or this device's session connected
    /// from elsewhere (`by` is `None`). Nothing reconnects by itself, so two
    /// PCs do not take the device back and forth; `connect` leaves the state.
    TakenOver {
        /// The PC that took the device over, as it named itself.
        by: Option<String>,
    },
}

/// State plus the device it belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    /// The state machine's state.
    pub state: SessionState,

    /// Device id of the active device, as hex.
    pub device_id: Option<String>,

    /// Name of the active device.
    pub device_name: Option<String>,

    /// The current connection carries encrypted data records.
    pub encrypted: bool,
}

/// Counters of one camera stream.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamStatsView {
    /// Stream (camera) number, 0 to 2.
    pub stream: u8,

    /// Records received per second, over the last interval.
    pub records_per_s: f32,

    /// Sequences declared lost (per connection).
    pub chunks_lost: u64,

    /// Duplicate records (per connection).
    pub duplicates: u64,

    /// Records older than expected (per connection).
    pub stale: u64,

    /// Frames decoded (per connection).
    pub frames_decoded: u64,

    /// Frames discarded, as estimated by the decoder (per connection).
    pub frames_discarded: u64,

    /// Frames decoded inside the loss-monitor window.
    pub window_decoded: u32,

    /// Frames discarded inside the loss-monitor window.
    pub window_discarded: u32,

    /// Frames decoded per second, over the last interval.
    pub decode_fps: f32,

    /// Frames handed to the UI channel (per connection).
    pub frames_forwarded: u64,

    /// Frames replaced by a newer one before the UI took them (per connection).
    pub frames_superseded: u64,

    /// The device left this camera out of capture (a fault, or a failed
    /// bring-up), so its silence is expected (per connection).
    pub excluded: bool,
}

/// Counters of the control session.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlStatsView {
    /// Round-trip time of the last `PING`, in milliseconds.
    pub ping_rtt_ms: Option<f32>,

    /// Automatic restarts requested during this connection.
    pub restarts: u32,

    /// Why the last restart of this connection was requested.
    pub last_restart_reason: Option<String>,
}

/// All counters.
///
/// Counters are per connection. They persist across epochs and automatic
/// restarts within one connection, stay readable after a disconnect or an
/// offline period (so the last connection can be inspected), and are reset to
/// zero when the next connection to any device is established, that is, when a
/// handshake is accepted. The per-second rates and the control counters follow
/// the same rule.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsView {
    /// One entry per camera stream.
    pub streams: Vec<StreamStatsView>,

    /// Control session counters.
    pub control: ControlStatsView,

    /// Datagrams on the data socket that were not valid records.
    pub bad_datagrams: u64,

    /// Datagrams on the data socket from an address other than the C5.
    pub foreign_datagrams: u64,
}

/// Severity of a log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    /// Normal progress.
    Info,
    /// Something went wrong but the client carries on.
    Warn,
    /// An operation failed.
    Error,
}

/// A line for the UI's log view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// Wall-clock time in Unix ms.
    pub ts_unix_ms: u64,

    /// Severity.
    pub level: LogLevel,

    /// Text.
    pub message: String,
}

/// A decoded frame for display.
pub struct FrameUpdate {
    /// Camera number, 0 to 2.
    pub stream: u8,

    /// Capture epoch the frame belongs to.
    pub epoch: u16,

    /// Position of the frame in its stream since the epoch started: frames
    /// decoded plus frames estimated lost before it. Exact when nothing was
    /// lost; after a loss the decoder's estimate may be off by a frame or two.
    pub frame_index: u64,

    /// 224 x 224 grayscale pixels, row-major.
    pub pixels: Box<[u8; FRAME_PIXELS]>,
}

impl fmt::Debug for FrameUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FrameUpdate")
            .field("stream", &self.stream)
            .field("epoch", &self.epoch)
            .field("frame_index", &self.frame_index)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_events_serialize_with_camel_case_tags() {
        // Property: the UI contract: adjacently tagged events, an internally
        // tagged state, camelCase field names.
        let event = ClientEvent::Session(SessionView {
            state: SessionState::Connected {
                capture: CaptureView::Running,
                epoch: Some(2),
            },
            device_id: Some("53494dc500000001".to_owned()),
            device_name: None,
            encrypted: true,
        });

        let json = serde_json::to_value(&event).expect("serialize");

        assert_eq!(json["type"], "session");
        assert_eq!(json["data"]["state"]["kind"], "connected");
        assert_eq!(json["data"]["state"]["capture"], "running");
        assert_eq!(json["data"]["state"]["epoch"], 2);
        assert_eq!(json["data"]["deviceId"], "53494dc500000001");
        assert_eq!(json["data"]["encrypted"], true);
    }

    #[test]
    fn errors_serialize_to_their_message() {
        // Property: a ClientError reaches the UI as a short string.
        let error = crate::ClientError::Rejected {
            reason: protocol::ReasonCode::BadProof,
            text: "bad proof".to_owned(),
        };

        let json = serde_json::to_value(&error).expect("serialize");

        assert_eq!(json, "handshake rejected: BAD_PROOF (bad proof)");
    }
}
