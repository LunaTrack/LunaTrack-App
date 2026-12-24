//! The UI-facing surface: serde-friendly snapshots and the event enum.
//!
//! Everything here serializes with camelCase field names so a UI layer can
//! forward the values unchanged. Frames travel separately, as raw pixels, over
//! the channel from [`Client::take_frame_receiver`](crate::Client::take_frame_receiver).

use std::fmt;
use std::sync::Arc;

use codec::FRAME_PIXELS;
use protocol::{
    CAMERA_CONFIGURED, CAMERA_FAULT, CAMERA_PRESENT, CAMERA_RECONNECTING, CaptureState,
    DATA_FLAG_ENCRYPTED, StatusResult, camera_fault_code,
};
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

    /// The device's settings changed without a request of this client.
    Device(DeviceEvent),
}

/// A device notice that makes the settings a UI shows stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeviceEvent {
    /// Another connection changed a domain: 0 capture, 1 device.
    ConfigChanged {
        /// The domain that changed.
        domain: u8,
    },

    /// The AG32 restarted and got the saved profile, so unsaved capture values
    /// are gone.
    Ag32Rebooted,

    /// A camera's timing needed more margin than the frame rate allowed, so
    /// the device widened its horizontal blanking and the camera may run
    /// slower than asked.
    CameraTimingMargin {
        /// The camera, 0 to 2.
        camera: u8,

        /// Horizontal blanking now in use.
        hblank: u16,

        /// How many margin steps have been taken.
        steps: u8,
    },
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

    /// This PC asks the device for encryption and refuses a plaintext connection.
    pub encrypt_data: bool,

    /// The device last answered plaintext although this PC requires encryption.
    pub encryption_refused: bool,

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

    /// Why the camera is left out, while `excluded` is set.
    pub excluded_reason: Option<LeftOutReason>,
}

/// Why the device leaves a camera out of capture.
///
/// Both `STATUS` and the events tell it. Firmware from before the reconnection
/// has no fault code in its `STATUS`, which then only tells
/// [`Absent`](Self::Absent), [`NotSetUp`](Self::NotSetUp) and
/// [`Faulted`](Self::Faulted).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LeftOutReason {
    /// The camera stopped sending data and the device is setting it up again.
    Reconnecting,
    /// The sensor did not answer its probe.
    Absent,
    /// The sensor answered but is not configured.
    NotSetUp,
    /// The sensor faulted, for a reason this client did not hear.
    Faulted,
    /// The SCCB bus did not complete a transaction.
    SccbTimeout,
    /// The I2C mux did not accept the channel.
    MuxFailed,
    /// A written register did not read back.
    VerifyFailed,
    /// The camera sends no data, and reconnecting it failed. The device goes on
    /// trying.
    NoFrames,
}

impl LeftOutReason {
    /// The reason a camera byte of `STATUS` gives, or `None` for a camera in
    /// capture: the AG32 leaves out a camera that is faulted or not configured.
    pub fn from_status(camera: u8) -> Option<Self> {
        if let Some(code @ 1..) = camera_fault_code(camera) {
            return Some(Self::from_fault(code));
        }

        // Without a fault code (older firmware) an absent camera also has the
        // fault bit, so absence is tested first.
        if camera & CAMERA_FAULT == 0 && camera & CAMERA_CONFIGURED != 0 {
            None
        } else if camera & CAMERA_FAULT == 0 && camera & CAMERA_RECONNECTING != 0 {
            Some(Self::Reconnecting)
        } else if camera & CAMERA_PRESENT == 0 {
            Some(Self::Absent)
        } else if camera & CAMERA_FAULT != 0 {
            Some(Self::Faulted)
        } else {
            Some(Self::NotSetUp)
        }
    }

    /// The reason to keep after a `STATUS` says `status`, given the one known
    /// `before`. Only "faulted" can hide what an event told; anything else in
    /// a `STATUS` is news, such as a camera that came back wrong after a reset
    /// whose `AG32_REBOOTED` was lost.
    pub(crate) fn after_status(before: Option<Self>, status: Self) -> Self {
        match before {
            Some(
                precise @ (Self::SccbTimeout
                | Self::MuxFailed
                | Self::VerifyFailed
                | Self::NoFrames),
            ) if status == Self::Faulted => precise,
            _ => status,
        }
    }

    /// The reason for a camera fault code of `EVENT` `CAMERA_FAULT`.
    pub fn from_fault(code: u8) -> Self {
        match code {
            1 => Self::Absent,
            2 => Self::SccbTimeout,
            3 => Self::MuxFailed,
            4 => Self::VerifyFailed,
            5 => Self::NoFrames,
            _ => Self::Faulted,
        }
    }
}

impl fmt::Display for LeftOutReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Reconnecting => "reconnecting",
            Self::Absent => "not found",
            Self::NotSetUp => "not set up",
            Self::Faulted => "faulted",
            Self::SccbTimeout => "SCCB timeout",
            Self::MuxFailed => "mux failed",
            Self::VerifyFailed => "register verify failed",
            Self::NoFrames => "no frames",
        })
    }
}

/// What `STATUS` says about one camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CameraStatusView {
    /// The C5 has no AG32 status yet.
    Unknown,
    /// In capture.
    Working,
    /// Left out of capture: the sensor did not answer.
    Absent,
    /// Left out of capture: the sensor is not configured.
    NotSetUp,
    /// Left out of capture while the device sets the camera up again.
    Reconnecting,
    /// Left out of capture: the sensor faulted.
    Faulted,
}

/// The decoded `DEVICE_INFO` result, with its flags spelled out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfoView {
    /// C5 firmware identity.
    pub c5_identity: String,

    /// AG32 firmware identity.
    pub ag32_identity: String,

    /// First 8 bytes of the SHA-256 of the AG32 bitstream in use, as hex.
    pub bitstream_prefix: String,

    /// AG32 `boot_id`.
    pub ag32_boot_id: u32,

    /// AG32 UART control version.
    pub uart_version: u8,

    /// C5 uptime, seconds.
    pub uptime_s: u32,

    /// C5 reset reason (`esp_reset_reason_t`).
    pub reset_reason: u8,

    /// Last fault code, 0 for none.
    pub last_fault: u8,

    /// Faults recorded since the last factory reset.
    pub fault_count: u16,

    /// Number of this C5 boot.
    pub boot_number: u32,

    /// This image still waits for its healthy run.
    pub trial: bool,

    /// An earlier image was rolled back.
    pub rolled_back: bool,

    /// The AG32 was programmed during this boot.
    pub ag32_programmed: bool,

    /// An external debug probe is active on the AG32 SWD port.
    pub probe_active: bool,

    /// A log recording is armed for the next boot.
    pub log_armed: bool,

    /// This boot is being recorded.
    pub log_recording: bool,

    /// A recording of an earlier boot is stored.
    pub log_stored: bool,

    /// The recording area is full.
    pub log_full: bool,

    /// The recording area is being erased.
    pub log_erasing: bool,
}

impl From<&protocol::DeviceInfo> for DeviceInfoView {
    fn from(info: &protocol::DeviceInfo) -> Self {
        let image = |flag: u8| info.image_flags & flag != 0;
        let log = |flag: u8| info.log_flags & flag != 0;

        Self {
            c5_identity: info.c5_identity.clone(),
            ag32_identity: info.ag32_identity.clone(),
            bitstream_prefix: crate::util::to_hex(&info.bitstream_sha256_prefix),
            ag32_boot_id: info.ag32_boot_id,
            uart_version: info.uart_version,
            uptime_s: info.uptime_s,
            reset_reason: info.reset_reason,
            last_fault: info.last_fault,
            fault_count: info.fault_count,
            boot_number: info.boot_number,
            trial: image(protocol::IMAGE_TRIAL),
            rolled_back: image(protocol::IMAGE_ROLLED_BACK),
            ag32_programmed: image(protocol::IMAGE_AG32_PROGRAMMED),
            probe_active: image(protocol::IMAGE_PROBE_ACTIVE),
            log_armed: log(protocol::LOG_RECORDING_ARMED),
            log_recording: log(protocol::LOG_RECORDING_NOW),
            log_stored: log(protocol::LOG_RECORDING_STORED),
            log_full: log(protocol::LOG_RECORDING_FULL),
            log_erasing: log(protocol::LOG_RECORDING_ERASING),
        }
    }
}

/// The decoded `STATUS` result.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    /// Capture state.
    pub capture: CaptureView,

    /// Capture epoch.
    pub epoch: u16,

    /// The data records of this connection are encrypted.
    pub encrypted: bool,

    /// State of each camera.
    pub cameras: [CameraStatusView; 3],

    /// Wi-Fi signal strength in dBm.
    pub rssi_dbm: i8,

    /// Wi-Fi primary channel.
    pub channel: u8,

    /// Wi-Fi PHY mode, by name.
    pub phy: &'static str,

    /// Lowest free heap of the C5 since boot, in bytes.
    pub min_free_heap: u32,

    /// The device's counters.
    pub counters: StatusCountersView,
}

/// The counters of `STATUS`. Those of the AG32 wrap modulo 2^32.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCountersView {
    /// C5 records forwarded.
    pub forwarded: u32,
    /// C5 records dropped (no PC, or send failure after retries).
    pub dropped: u32,
    /// C5 send retries (lwIP out of buffers).
    pub send_retries: u32,
    /// C5 READY-low events.
    pub ready_low: u32,
    /// C5 UART link errors (timeouts and bad frames).
    pub uart_errors: u32,
    /// AG32 records sent.
    pub ag32_records_sent: u32,
    /// AG32 SPI errors.
    pub ag32_spi_errors: u32,
    /// AG32 source overruns.
    pub ag32_source_overruns: u32,
    /// AG32 queue overruns.
    pub ag32_queue_overruns: u32,
    /// AG32 CRC errors.
    pub ag32_crc_errors: u32,
    /// AG32 DMA errors.
    pub ag32_dma_errors: u32,
    /// AG32 control errors (CRC and format).
    pub ag32_control_errors: u32,
}

impl From<&StatusResult> for StatusView {
    fn from(status: &StatusResult) -> Self {
        // All zero means the C5 has no AG32 status yet, not three dead cameras.
        let known = status.cameras != [0; 3];

        let cameras = status.cameras.map(|camera| {
            if !known {
                return CameraStatusView::Unknown;
            }

            match LeftOutReason::from_status(camera) {
                None => CameraStatusView::Working,
                Some(LeftOutReason::Absent) => CameraStatusView::Absent,
                Some(LeftOutReason::NotSetUp) => CameraStatusView::NotSetUp,
                Some(LeftOutReason::Reconnecting) => CameraStatusView::Reconnecting,
                Some(_) => CameraStatusView::Faulted,
            }
        });

        let phy = match status.phy {
            0 => "11a",
            1 => "HT20",
            2 => "HT40",
            3 => "VHT20",
            4 => "HE20",
            5 => "11b/g",
            _ => "other",
        };

        Self {
            capture: status.capture_state.into(),
            epoch: status.capture_epoch,
            encrypted: status.data_flags & DATA_FLAG_ENCRYPTED != 0,
            cameras,
            rssi_dbm: status.rssi_dbm,
            channel: status.channel,
            phy,
            min_free_heap: status.min_free_heap,
            counters: StatusCountersView {
                forwarded: status.forwarded,
                dropped: status.dropped,
                send_retries: status.send_retries,
                ready_low: status.ready_low,
                uart_errors: status.uart_errors,
                ag32_records_sent: status.ag32_records_sent,
                ag32_spi_errors: status.ag32_spi_errors,
                ag32_source_overruns: status.ag32_source_overruns,
                ag32_queue_overruns: status.ag32_queue_overruns,
                ag32_crc_errors: status.ag32_crc_errors,
                ag32_dma_errors: status.ag32_dma_errors,
                ag32_control_errors: status.ag32_control_errors,
            },
        }
    }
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

/// Sees every decoded frame on the decode threads, before UI pacing.
pub type FrameTap = Arc<dyn Fn(&FrameUpdate) + Send + Sync>;

#[cfg(test)]
mod tests {
    use super::*;

    /// A `STATUS` result as the spec lays it out, with `cameras` at offset 52.
    fn status_bytes(cameras: [u8; 3]) -> Vec<u8> {
        let mut bytes = vec![2]; // RUNNING
        bytes.extend_from_slice(&7u16.to_le_bytes());
        bytes.push(DATA_FLAG_ENCRYPTED);

        // Twelve counters holding 1 to 12, in the order of the table.
        for counter in 1u32..=12 {
            bytes.extend_from_slice(&counter.to_le_bytes());
        }

        bytes.extend_from_slice(&cameras);
        bytes.push(-52i8 as u8);
        bytes.push(36);
        bytes.push(4);
        bytes.extend_from_slice(&180_224u32.to_le_bytes());
        assert_eq!(bytes.len(), 62);

        bytes
    }

    fn view_of(cameras: [u8; 3]) -> StatusView {
        StatusView::from(&StatusResult::decode(&status_bytes(cameras)).expect("decode"))
    }

    #[test]
    fn status_view_follows_the_spec_layout() {
        // Property: every field lands in its place, the counters in spec order.
        let working = CAMERA_PRESENT | CAMERA_CONFIGURED;
        let view = view_of([working, working, working]);

        assert_eq!(view.capture, CaptureView::Running);
        assert_eq!(view.epoch, 7);
        assert!(view.encrypted);
        assert_eq!(view.rssi_dbm, -52);
        assert_eq!(view.channel, 36);
        assert_eq!(view.phy, "HE20");
        assert_eq!(view.min_free_heap, 180_224);
        assert_eq!(view.counters.forwarded, 1);
        assert_eq!(view.counters.uart_errors, 5);
        assert_eq!(view.counters.ag32_records_sent, 6);
        assert_eq!(view.counters.ag32_control_errors, 12);
    }

    #[test]
    fn status_view_names_the_state_of_each_camera() {
        // Property: absence wins over the fault bit an absent camera also has.
        let view = view_of([
            CAMERA_FAULT,
            CAMERA_PRESENT,
            CAMERA_PRESENT | CAMERA_CONFIGURED | CAMERA_FAULT,
        ]);

        assert_eq!(
            view.cameras,
            [
                CameraStatusView::Absent,
                CameraStatusView::NotSetUp,
                CameraStatusView::Faulted
            ]
        );
    }

    #[test]
    fn a_configured_camera_without_a_fault_is_in_capture() {
        // Property: the AG32's rule decides, whatever the present bit says.
        assert_eq!(LeftOutReason::from_status(CAMERA_CONFIGURED), None);
        assert_eq!(
            LeftOutReason::from_status(CAMERA_PRESENT | CAMERA_CONFIGURED),
            None
        );
    }

    #[test]
    fn a_fault_code_in_the_status_tells_the_precise_reason() {
        // Property: a pulled cable reads absent and faulted with NO_FRAMES, and
        // the code of what started it wins; reconnecting is no fault.
        let no_frames = CAMERA_FAULT | (5 << 4);

        assert_eq!(
            LeftOutReason::from_status(no_frames),
            Some(LeftOutReason::NoFrames)
        );
        assert_eq!(
            LeftOutReason::from_status(CAMERA_PRESENT | no_frames),
            Some(LeftOutReason::NoFrames)
        );
        assert_eq!(
            LeftOutReason::from_status(CAMERA_RECONNECTING),
            Some(LeftOutReason::Reconnecting)
        );
        assert_eq!(
            LeftOutReason::from_status(CAMERA_PRESENT | CAMERA_RECONNECTING),
            Some(LeftOutReason::Reconnecting)
        );
        assert_eq!(
            view_of([no_frames, CAMERA_RECONNECTING, 0]).cameras,
            [
                CameraStatusView::Faulted,
                CameraStatusView::Reconnecting,
                CameraStatusView::Absent
            ]
        );
    }

    #[test]
    fn status_keeps_a_precise_reason_and_replaces_the_rest() {
        // Property: "faulted" adds nothing to an event's reason, while a generic
        // reason, or a state that only a reset explains, follows the STATUS.
        use LeftOutReason::{Absent, Faulted, NoFrames, NotSetUp};

        assert_eq!(LeftOutReason::after_status(None, Faulted), Faulted);
        assert_eq!(
            LeftOutReason::after_status(Some(NoFrames), Faulted),
            NoFrames
        );
        assert_eq!(LeftOutReason::after_status(Some(NoFrames), Absent), Absent);
        assert_eq!(
            LeftOutReason::after_status(Some(Absent), NotSetUp),
            NotSetUp
        );
        assert_eq!(LeftOutReason::after_status(Some(Absent), Faulted), Faulted);
    }

    #[test]
    fn status_view_does_not_call_an_unread_status_dead_cameras() {
        // Property: all zero means the C5 has no AG32 status yet.
        assert_eq!(view_of([0; 3]).cameras, [CameraStatusView::Unknown; 3]);
    }

    #[test]
    fn left_out_reason_maps_every_camera_fault_code() {
        // Property: the codes of CONTROL_UART.md, and a later code stays a fault.
        assert_eq!(LeftOutReason::from_fault(1), LeftOutReason::Absent);
        assert_eq!(LeftOutReason::from_fault(2), LeftOutReason::SccbTimeout);
        assert_eq!(LeftOutReason::from_fault(3), LeftOutReason::MuxFailed);
        assert_eq!(LeftOutReason::from_fault(4), LeftOutReason::VerifyFailed);
        assert_eq!(LeftOutReason::from_fault(5), LeftOutReason::NoFrames);
        assert_eq!(LeftOutReason::from_fault(99), LeftOutReason::Faulted);
    }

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
    fn timing_margin_event_serializes_with_a_kind_tag() {
        // Property: the UI contract: a flat object tagged by `kind`.
        let event = DeviceEvent::CameraTimingMargin {
            camera: 1,
            hblank: 220,
            steps: 2,
        };

        let json = serde_json::to_value(event).expect("serialize");

        assert_eq!(
            json,
            serde_json::json!({
                "kind": "cameraTimingMargin",
                "camera": 1,
                "hblank": 220,
                "steps": 2
            })
        );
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
