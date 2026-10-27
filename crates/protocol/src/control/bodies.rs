//! Typed bodies of the amended control v2: configure entries, device actions,
//! update requests, `LOG` and `EVENT`, and the `ACK` results of `STATUS`,
//! `DEVICE_INFO`, `LIST_SESSIONS`, `UPDATE_BEGIN` and `UPDATE_STATUS`.
//!
//! Request tails and unsolicited messages are part of [`C2S`](super::codec::C2S)
//! and [`S2C`](super::codec::S2C). `ACK` results stay opaque bytes in
//! [`S2C::Ack`](super::codec::S2C::Ack); the result types here encode and
//! decode them, because only the request tells which layout applies.

use super::codec::ControlError;
use super::types::{
    CaptureState, DeviceId, MAX_IDENTITY_BYTES, MAX_LOG_TEXT_BYTES, MAX_NAME_BYTES, SessionId,
    UnknownValue,
};
use super::wire::{BodyReader, BodyWriter};

/// Longest string a configure entry can carry (its length is one byte).
const MAX_ENTRY_STRING_BYTES: usize = 255;

/// Defines a `u8` enum with `TryFrom<u8>` and a spec name per variant.
macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $value:literal => $text:literal, )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name {
            $( $(#[$vmeta])* $variant = $value, )*
        }

        impl TryFrom<u8> for $name {
            type Error = UnknownValue;

            fn try_from(value: u8) -> Result<Self, UnknownValue> {
                match value {
                    $( $value => Ok(Self::$variant), )*
                    other => Err(UnknownValue(other)),
                }
            }
        }

        impl $name {
            /// The specification's name of the value.
            pub fn name(self) -> &'static str {
                match self {
                    $( Self::$variant => $text, )*
                }
            }
        }
    };
}

/// Reads a `wire_enum` byte, mapping an unknown value to `BadBody(what)`.
fn read_enum<T: TryFrom<u8>>(
    r: &mut BodyReader<'_>,
    what: &'static str,
) -> Result<T, ControlError> {
    T::try_from(r.u8()?).map_err(|_| ControlError::BadBody(what))
}

// ---------------------------------------------------------------------------
// Configure requests and results

wire_enum! {
    /// Configure operation (`CONFIGURE_CAPTURE` and `CONFIGURE_DEVICE`).
    pub enum ConfigOp {
        /// Read the named parameters.
        Get = 0 => "GET",
        /// Apply new values, volatile until `SAVE`.
        Set = 1 => "SET",
        /// Persist the values in effect as boot defaults.
        Save = 2 => "SAVE",
        /// Restore the factory defaults.
        Reset = 3 => "RESET",
    }
}

/// `param` of a `GET` or `RESET` entry that names every parameter of its target.
pub const PARAM_WILDCARD: u8 = 0xFF;

/// `target` of a global numeric parameter.
pub const TARGET_GLOBAL: u8 = 0xFF;

/// `target` that marks the string entry form.
pub const TARGET_STRING: u8 = 0xFE;

/// Parameter numbers of the capture domain (`CONFIG_PARAMS.md`).
pub mod capture_param {
    /// Camera clock request, kHz (global, stopped).
    pub const XCLK_KHZ: u8 = 0x01;
    /// IR LED PWM frequency, Hz (global, live).
    pub const LED_PWM_HZ: u8 = 0x02;
    /// IR LED policy: 0 off, 1 while capturing, 2 always (global, live).
    pub const LED_POLICY: u8 = 0x03;
    /// IR LED duty, per mille (camera, live).
    pub const LED_DUTY: u8 = 0x10;
    /// Horizontal mirror (camera, live).
    pub const FLIP_X: u8 = 0x11;
    /// Vertical flip (camera, live).
    pub const FLIP_Y: u8 = 0x12;
    /// Crop scale: 0 subsampled, 1 full resolution (camera, stopped).
    pub const ROI_SCALE: u8 = 0x13;
    /// Crop window left column (camera, live).
    pub const ROI_X: u8 = 0x14;
    /// Crop window top row (camera, live).
    pub const ROI_Y: u8 = 0x15;
    /// Automatic exposure and gain (camera, live).
    pub const AEC_ENABLE: u8 = 0x16;
    /// Target mean luma of the automatic exposure (camera, live).
    pub const AEC_TARGET: u8 = 0x17;
    /// Manual exposure, microseconds (camera, live).
    pub const EXPOSURE_US: u8 = 0x18;
    /// Global gain in 1/16 steps (camera, live).
    pub const GAIN: u8 = 0x19;
    /// Luma offset (camera, live).
    pub const BRIGHTNESS: u8 = 0x1A;
    /// Luma contrast, percent (camera, live).
    pub const CONTRAST: u8 = 0x1B;
    /// Edge enhancement level (camera, live).
    pub const SHARPNESS: u8 = 0x1C;
    /// Noise filter level (camera, live).
    pub const DENOISE: u8 = 0x1D;
    /// Anti-banding: 0, 50 or 60 Hz (camera, live).
    pub const ANTI_BANDING: u8 = 0x1E;
    /// Vertical blanking, rows (camera, stopped).
    pub const VBLANK_ROWS: u8 = 0x1F;
    /// Horizontal blanking, pixel clocks (camera, stopped).
    pub const HBLANK_PIXELS: u8 = 0x20;
    /// Sensor test image (camera, live).
    pub const TEST_PATTERN: u8 = 0x21;
    /// Debug access to one sensor register (camera, needs `DEBUG_ENABLE`).
    pub const RAW_REG: u8 = 0x30;
    /// Exposure in effect, microseconds (camera, read-only).
    pub const ACTUAL_EXPOSURE_US: u8 = 0x40;
    /// Gain in effect, 1/16 steps (camera, read-only).
    pub const ACTUAL_GAIN: u8 = 0x41;
    /// Sensor chip id, −1 if absent (camera, read-only).
    pub const CHIP_ID: u8 = 0x42;
}

/// Parameter numbers of the device domain (`CONFIG_PARAMS.md`).
pub mod device_param {
    /// Data record encryption policy: 0 off, 1 allowed, 2 required.
    pub const DATA_ENCRYPTION: u8 = 0x01;
    /// `LOG` sources: bit 0 C5, bit 1 AG32.
    pub const LOG_FORWARD: u8 = 0x02;
    /// Lowest C5 log level kept.
    pub const LOG_LEVEL_C5: u8 = 0x03;
    /// Lowest AG32 log level kept.
    pub const LOG_LEVEL_AG32: u8 = 0x04;
    /// Broadcast `DISCOVERY` while idle.
    pub const DISCOVERY_ENABLE: u8 = 0x05;
    /// Station transmit power, dBm.
    pub const WIFI_TX_POWER: u8 = 0x06;
    /// Station band: 0 5 GHz, 1 2.4 GHz, 2 both.
    pub const WIFI_BAND: u8 = 0x07;
    /// Status LED brightness in its idle and streaming states.
    pub const STATUS_LED_BRIGHTNESS: u8 = 0x08;
    /// Status LED dark while capture runs.
    pub const STATUS_LED_CAPTURE_OFF: u8 = 0x09;
    /// Allows `RAW_REG`.
    pub const DEBUG_ENABLE: u8 = 0x0A;
    /// Device name (string form).
    pub const DEVICE_NAME: u8 = 0x20;
    /// Confirmation entry that must accompany a lowered `DATA_ENCRYPTION`.
    pub const CONFIRM: u8 = 0x7F;
}

/// One configure entry, numeric or string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigEntry {
    /// `param`, `target` (camera 0–2 or [`TARGET_GLOBAL`]), `value` i32.
    Numeric {
        /// Parameter number.
        param: u8,
        /// Camera index or [`TARGET_GLOBAL`].
        target: u8,
        /// Value.
        value: i32,
    },

    /// `param`, target [`TARGET_STRING`], `value` string.
    Text {
        /// Parameter number.
        param: u8,
        /// Value.
        value: String,
    },
}

impl ConfigEntry {
    /// A numeric entry.
    pub fn numeric(param: u8, target: u8, value: i32) -> Self {
        Self::Numeric {
            param,
            target,
            value,
        }
    }

    /// A string entry.
    pub fn text(param: u8, value: impl Into<String>) -> Self {
        Self::Text {
            param,
            value: value.into(),
        }
    }

    /// The parameter number.
    pub fn param(&self) -> u8 {
        match self {
            Self::Numeric { param, .. } | Self::Text { param, .. } => *param,
        }
    }

    fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        match self {
            Self::Numeric {
                param,
                target,
                value,
            } => {
                // The string marker cannot double as a numeric target.
                if *target == TARGET_STRING {
                    return Err(ControlError::BadBody(
                        "numeric entry with the string target",
                    ));
                }
                Ok(w.u8(*param).u8(*target).i32(*value))
            }
            Self::Text { param, value } => w
                .u8(*param)
                .u8(TARGET_STRING)
                .string(value, MAX_ENTRY_STRING_BYTES),
        }
    }

    fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        let param = r.u8()?;
        let target = r.u8()?;

        // The target byte selects the entry form.
        if target == TARGET_STRING {
            Ok(Self::Text {
                param,
                value: r.string(MAX_ENTRY_STRING_BYTES)?,
            })
        } else {
            Ok(Self::Numeric {
                param,
                target,
                value: r.i32()?,
            })
        }
    }
}

/// Body of a configure request after `conn_id`, and of its `ACK` result:
/// `op`, `count` and the entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configure {
    /// Operation.
    pub op: ConfigOp,

    /// Entries in request order.
    pub entries: Vec<ConfigEntry>,
}

impl Configure {
    pub(crate) fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        let count = u8::try_from(self.entries.len())
            .map_err(|_| ControlError::BadBody("more than 255 configure entries"))?;

        let mut w = w.u8(self.op as u8).u8(count);
        for entry in &self.entries {
            w = entry.write(w)?;
        }
        Ok(w)
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        let op = read_enum(r, "unknown configure op")?;
        let count = r.u8()?;

        // The body must hold exactly `count` entries; the caller checks the end.
        let entries = (0..count)
            .map(|_| ConfigEntry::read(r))
            .collect::<Result<_, _>>()?;

        Ok(Self { op, entries })
    }

    /// Encodes the body (the `ACK` result form).
    pub fn encode(&self) -> Result<Vec<u8>, ControlError> {
        Ok(self.write(BodyWriter::new())?.into_inner())
    }

    /// Decodes a configure `ACK` result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, Self::read)
    }
}

/// Runs `read` over `bytes` and requires it to consume every byte.
fn decode_whole<T>(
    bytes: &[u8],
    read: impl FnOnce(&mut BodyReader<'_>) -> Result<T, ControlError>,
) -> Result<T, ControlError> {
    let mut r = BodyReader::new(bytes);
    let value = read(&mut r)?;
    r.finish()?;
    Ok(value)
}

// ---------------------------------------------------------------------------
// DEVICE_ACTION

/// `DEVICE_ACTION` body after `conn_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceAction {
    /// Restart the C5.
    Reboot,

    /// Reset the AG32 and re-send the saved capture profile.
    RebootAg32,

    /// Restart the C5 into setup mode.
    EnterSetup,

    /// Erase credentials, sessions and settings; `confirm` must be
    /// [`CONFIRM_VALUE`](super::types::CONFIRM_VALUE).
    FactoryReset {
        /// Confirmation value.
        confirm: u32,
    },

    /// List the stored sessions.
    ListSessions,

    /// Remove a session, or every other one when zero.
    RevokeSession(SessionId),

    /// An action number this crate does not know; the C5 answers `UNSUPPORTED`.
    Other {
        /// Action number.
        action: u8,
        /// Argument bytes.
        args: Vec<u8>,
    },
}

impl DeviceAction {
    /// The action number on the wire.
    pub fn code(&self) -> u8 {
        match self {
            Self::Reboot => 1,
            Self::RebootAg32 => 2,
            Self::EnterSetup => 3,
            Self::FactoryReset { .. } => 4,
            Self::ListSessions => 5,
            Self::RevokeSession(_) => 6,
            Self::Other { action, .. } => *action,
        }
    }

    /// The specification's name of the action.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Reboot => "REBOOT",
            Self::RebootAg32 => "REBOOT_AG32",
            Self::EnterSetup => "ENTER_SETUP",
            Self::FactoryReset { .. } => "FACTORY_RESET",
            Self::ListSessions => "LIST_SESSIONS",
            Self::RevokeSession(_) => "REVOKE_SESSION",
            Self::Other { .. } => "UNKNOWN",
        }
    }

    pub(crate) fn write(&self, w: BodyWriter) -> BodyWriter {
        let w = w.u8(self.code());

        match self {
            Self::FactoryReset { confirm } => w.u32(*confirm),
            Self::RevokeSession(session_id) => w.bytes(&session_id.0),
            Self::Other { args, .. } => w.bytes(args),
            _ => w,
        }
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        Ok(match r.u8()? {
            1 => Self::Reboot,
            2 => Self::RebootAg32,
            3 => Self::EnterSetup,
            4 => Self::FactoryReset { confirm: r.u32()? },
            5 => Self::ListSessions,
            6 => Self::RevokeSession(SessionId(r.array()?)),

            // Unknown actions still parse, so the C5 can answer UNSUPPORTED.
            action => Self::Other {
                action,
                args: r.rest()?,
            },
        })
    }
}

/// One stored session in the `LIST_SESSIONS` result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionEntry {
    /// Session id.
    pub session_id: SessionId,

    /// Seconds since its last handshake.
    pub idle_s: u32,

    /// Whether it is the session of the asking connection.
    pub current: bool,
}

/// `LIST_SESSIONS` result: `total` u8 and the entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionList(pub Vec<SessionEntry>);

impl SessionList {
    /// Encodes the result.
    pub fn encode(&self) -> Result<Vec<u8>, ControlError> {
        let total = u8::try_from(self.0.len())
            .map_err(|_| ControlError::BadBody("more than 255 sessions"))?;

        let mut w = BodyWriter::new().u8(total);
        for entry in &self.0 {
            w = w
                .bytes(&entry.session_id.0)
                .u32(entry.idle_s)
                .u8(u8::from(entry.current));
        }
        Ok(w.into_inner())
    }

    /// Decodes the result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, |r| {
            let total = r.u8()?;
            let entries = (0..total)
                .map(|_| {
                    Ok(SessionEntry {
                        session_id: SessionId(r.array()?),
                        idle_s: r.u32()?,
                        current: r.flag()?,
                    })
                })
                .collect::<Result<_, ControlError>>()?;
            Ok(Self(entries))
        })
    }
}

// ---------------------------------------------------------------------------
// STATUS

/// Camera status bit: the sensor answered its probe.
pub const CAMERA_PRESENT: u8 = 0x01;
/// Camera status bit: the sensor is configured.
pub const CAMERA_CONFIGURED: u8 = 0x02;
/// Camera status bit: the sensor faulted.
pub const CAMERA_FAULT: u8 = 0x04;

/// `STATUS` result (62 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusResult {
    /// Capture state.
    pub capture_state: CaptureState,
    /// Capture epoch.
    pub capture_epoch: u16,
    /// `data_flags` of this connection.
    pub data_flags: u8,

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

    /// Per camera: [`CAMERA_PRESENT`], [`CAMERA_CONFIGURED`], [`CAMERA_FAULT`].
    pub cameras: [u8; 3],

    /// Wi-Fi RSSI, dBm.
    pub rssi_dbm: i8,
    /// Wi-Fi primary channel.
    pub channel: u8,
    /// Wi-Fi PHY mode: 0 11a, 1 HT20, 2 HT40, 3 VHT20, 4 HE20, 5 11b/g, 255 other.
    pub phy: u8,
    /// C5 minimum free heap since boot, bytes.
    pub min_free_heap: u32,
}

impl StatusResult {
    /// Encodes the result.
    pub fn encode(&self) -> Vec<u8> {
        BodyWriter::new()
            .u8(self.capture_state as u8)
            .u16(self.capture_epoch)
            .u8(self.data_flags)
            .u32(self.forwarded)
            .u32(self.dropped)
            .u32(self.send_retries)
            .u32(self.ready_low)
            .u32(self.uart_errors)
            .u32(self.ag32_records_sent)
            .u32(self.ag32_spi_errors)
            .u32(self.ag32_source_overruns)
            .u32(self.ag32_queue_overruns)
            .u32(self.ag32_crc_errors)
            .u32(self.ag32_dma_errors)
            .u32(self.ag32_control_errors)
            .bytes(&self.cameras)
            .u8(self.rssi_dbm as u8)
            .u8(self.channel)
            .u8(self.phy)
            .u32(self.min_free_heap)
            .into_inner()
    }

    /// Decodes the result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, |r| {
            Ok(Self {
                capture_state: read_capture_state(r)?,
                capture_epoch: r.u16()?,
                data_flags: r.u8()?,
                forwarded: r.u32()?,
                dropped: r.u32()?,
                send_retries: r.u32()?,
                ready_low: r.u32()?,
                uart_errors: r.u32()?,
                ag32_records_sent: r.u32()?,
                ag32_spi_errors: r.u32()?,
                ag32_source_overruns: r.u32()?,
                ag32_queue_overruns: r.u32()?,
                ag32_crc_errors: r.u32()?,
                ag32_dma_errors: r.u32()?,
                ag32_control_errors: r.u32()?,
                cameras: r.array()?,
                rssi_dbm: r.u8()? as i8,
                channel: r.u8()?,
                phy: r.u8()?,
                min_free_heap: r.u32()?,
            })
        })
    }
}

/// Reads a capture state byte.
fn read_capture_state(r: &mut BodyReader<'_>) -> Result<CaptureState, ControlError> {
    read_enum(r, "unknown capture state")
}

// ---------------------------------------------------------------------------
// DEVICE_INFO

/// Image flag: this C5 image is on trial (its update self-test has not passed).
pub const IMAGE_TRIAL: u8 = 0x01;
/// Image flag: an earlier image was rolled back.
pub const IMAGE_ROLLED_BACK: u8 = 0x02;
/// Image flag: the AG32 was programmed during this boot.
pub const IMAGE_AG32_PROGRAMMED: u8 = 0x04;
/// Image flag: an external debug probe is active on the AG32 SWD port.
pub const IMAGE_PROBE_ACTIVE: u8 = 0x08;

wire_enum! {
    /// Fault codes shared by `DEVICE_INFO`, the setup page and `EVENT`.
    pub enum FaultCode {
        /// No fault.
        None = 0 => "none",
        /// 3 boots without reaching a healthy run.
        CrashLoop = 1 => "crash loop",
        /// Wi-Fi station failure.
        WifiStation = 2 => "Wi-Fi station failure",
        /// The AG32 does not answer.
        Ag32Unreachable = 3 => "AG32 unreachable",
        /// Programming the AG32 failed.
        Ag32Programming = 4 => "AG32 programming failed",
        /// A camera faulted.
        Camera = 5 => "camera fault",
        /// Repeated capture faults.
        CaptureLoop = 6 => "capture fault loop",
        /// No Wi-Fi credentials stored.
        NoCredentials = 7 => "no Wi-Fi credentials",
    }
}

/// `DEVICE_INFO` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// Device id.
    pub device_id: DeviceId,
    /// C5 uptime, seconds.
    pub uptime_s: u32,
    /// C5 reset reason (`esp_reset_reason_t`).
    pub reset_reason: u8,
    /// Last fault code ([`FaultCode`]), 0 for none.
    pub last_fault: u8,
    /// Faults recorded since the last factory reset.
    pub fault_count: u16,
    /// AG32 UART control version.
    pub uart_version: u8,
    /// AG32 `boot_id`.
    pub ag32_boot_id: u32,
    /// First 8 bytes of the SHA-256 of the AG32 bitstream in use.
    pub bitstream_sha256_prefix: [u8; 8],
    /// C5 firmware identity.
    pub c5_identity: String,
    /// AG32 firmware identity.
    pub ag32_identity: String,
    /// Device name.
    pub name: String,
    /// [`IMAGE_TRIAL`], [`IMAGE_ROLLED_BACK`], [`IMAGE_AG32_PROGRAMMED`], [`IMAGE_PROBE_ACTIVE`].
    pub image_flags: u8,
}

impl DeviceInfo {
    /// Encodes the result.
    pub fn encode(&self) -> Result<Vec<u8>, ControlError> {
        Ok(BodyWriter::new()
            .bytes(&self.device_id.0)
            .u32(self.uptime_s)
            .u8(self.reset_reason)
            .u8(self.last_fault)
            .u16(self.fault_count)
            .u8(self.uart_version)
            .u32(self.ag32_boot_id)
            .bytes(&self.bitstream_sha256_prefix)
            .string(&self.c5_identity, MAX_IDENTITY_BYTES)?
            .string(&self.ag32_identity, MAX_IDENTITY_BYTES)?
            .string(&self.name, MAX_NAME_BYTES)?
            .u8(self.image_flags)
            .into_inner())
    }

    /// Decodes the result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, |r| {
            Ok(Self {
                device_id: DeviceId(r.array()?),
                uptime_s: r.u32()?,
                reset_reason: r.u8()?,
                last_fault: r.u8()?,
                fault_count: r.u16()?,
                uart_version: r.u8()?,
                ag32_boot_id: r.u32()?,
                bitstream_sha256_prefix: r.array()?,
                c5_identity: r.string(MAX_IDENTITY_BYTES)?,
                ag32_identity: r.string(MAX_IDENTITY_BYTES)?,
                name: r.string(MAX_NAME_BYTES)?,
                image_flags: r.u8()?,
            })
        })
    }
}

// ---------------------------------------------------------------------------
// UPDATE_BEGIN and UPDATE_STATUS

/// `UPDATE_BEGIN` body after `conn_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateBegin {
    /// Image size in bytes; 0 cancels a pending update.
    pub image_bytes: u32,

    /// SHA-256 of the whole image.
    pub sha256: [u8; 32],

    /// Version for display, at most 32 bytes.
    pub version: String,
}

impl UpdateBegin {
    pub(crate) fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        w.u32(self.image_bytes)
            .bytes(&self.sha256)
            .string(&self.version, MAX_IDENTITY_BYTES)
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        Ok(Self {
            image_bytes: r.u32()?,
            sha256: r.array()?,
            version: r.string(MAX_IDENTITY_BYTES)?,
        })
    }
}

/// `UPDATE_BEGIN` result: where to send the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateTicket {
    /// TCP port of the C5 update socket.
    pub port: u16,

    /// Token to send before the image.
    pub token: [u8; 16],
}

impl UpdateTicket {
    /// Encodes the result.
    pub fn encode(&self) -> Vec<u8> {
        BodyWriter::new()
            .u16(self.port)
            .bytes(&self.token)
            .into_inner()
    }

    /// Decodes the result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, |r| {
            Ok(Self {
                port: r.u16()?,
                token: r.array()?,
            })
        })
    }
}

wire_enum! {
    /// `UPDATE_STATUS` state.
    pub enum UpdateState {
        /// No transfer.
        Idle = 0 => "idle",
        /// Waiting for the TCP connection.
        WaitingForTcp = 1 => "waiting for TCP",
        /// Receiving the image.
        Receiving = 2 => "receiving",
        /// Verifying the image.
        Verifying = 3 => "verifying",
        /// Verified; boots on the next restart.
        Ready = 4 => "ready",
        /// The transfer failed.
        Failed = 5 => "failed",
        /// The new image runs its self-test.
        SelfTest = 6 => "self-test",
        /// The new image passed its self-test.
        Confirmed = 7 => "confirmed",
        /// The new image was rolled back.
        RolledBack = 8 => "rolled back",
    }
}

impl UpdateState {
    /// Whether the update has reached a final outcome for the PC to report.
    pub fn is_final(self) -> bool {
        matches!(self, Self::Failed | Self::Confirmed | Self::RolledBack)
    }
}

wire_enum! {
    /// `UPDATE_STATUS` error: why a transfer failed or an update rolled back.
    pub enum UpdateError {
        /// No error.
        None = 0 => "none",
        /// No connection or no data in time.
        Timeout = 1 => "timeout",
        /// Wrong token.
        WrongToken = 2 => "wrong token",
        /// More or fewer bytes than announced.
        WrongLength = 3 => "wrong length",
        /// The image does not hash to the announced SHA-256.
        Sha256Mismatch = 4 => "SHA-256 mismatch",
        /// Not a valid C5 app image.
        InvalidImage = 5 => "invalid image",
        /// Writing the update partition failed.
        FlashError = 6 => "flash error",
        /// Cancelled by `UPDATE_BEGIN` with zero bytes.
        Cancelled = 7 => "cancelled",
        /// The embedded AG32 images are damaged.
        Ag32ImagesDamaged = 8 => "AG32 images damaged",
        /// Programming the AG32 failed.
        Ag32Programming = 9 => "AG32 programming failed",
        /// The AG32 did not pair with the new image.
        Ag32NotPaired = 10 => "AG32 not paired",
        /// A camera that worked before the update failed.
        CameraRegression = 11 => "camera regression",
        /// A stream that worked before the update failed.
        CaptureRegression = 12 => "capture regression",
        /// Wi-Fi worked before the update and failed after it.
        WifiRegression = 13 => "Wi-Fi regression",
        /// The self-test did not finish in time.
        SelfTestTimeout = 14 => "self-test timeout",
        /// The C5 reset during the self-test.
        ResetDuringSelfTest = 15 => "reset during self-test",
    }
}

/// `UPDATE_STATUS` result, also carried by `EVENT` `UPDATE_PROGRESS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateStatus {
    /// State.
    pub state: UpdateState,
    /// Bytes received.
    pub received: u32,
    /// `image_bytes` of the update.
    pub image_bytes: u32,
    /// Error.
    pub error: UpdateError,
    /// The camera (camera regression) or stream (capture regression), else `0xFF`.
    pub detail: u8,
    /// C5 identity of the update; empty until known.
    pub target: String,
}

impl UpdateStatus {
    pub(crate) fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        w.u8(self.state as u8)
            .u32(self.received)
            .u32(self.image_bytes)
            .u8(self.error as u8)
            .u8(self.detail)
            .string(&self.target, MAX_IDENTITY_BYTES)
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        Ok(Self {
            state: read_enum(r, "unknown update state")?,
            received: r.u32()?,
            image_bytes: r.u32()?,
            error: read_enum(r, "unknown update error")?,
            detail: r.u8()?,
            target: r.string(MAX_IDENTITY_BYTES)?,
        })
    }

    /// Encodes the result.
    pub fn encode(&self) -> Result<Vec<u8>, ControlError> {
        Ok(self.write(BodyWriter::new())?.into_inner())
    }

    /// Decodes the result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, Self::read)
    }
}

// ---------------------------------------------------------------------------
// LOG and EVENT

wire_enum! {
    /// Source of a `LOG` line.
    pub enum LogSource {
        /// The ESP32-C5.
        C5 = 0 => "C5",
        /// The AG32.
        Ag32 = 1 => "AG32",
    }
}

wire_enum! {
    /// Level of a `LOG` line.
    pub enum LogLevel {
        /// Error.
        Error = 0 => "error",
        /// Warning.
        Warning = 1 => "warning",
        /// Information.
        Info = 2 => "info",
        /// Debug.
        Debug = 3 => "debug",
    }
}

/// `LOG` body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    /// Connection id.
    pub conn_id: u32,
    /// Chip that logged the line.
    pub source: LogSource,
    /// Level.
    pub level: LogLevel,
    /// Lines the source dropped before this one, saturating.
    pub dropped: u16,
    /// Source uptime, milliseconds.
    pub uptime_ms: u32,
    /// Text without a line terminator, at most 200 bytes.
    pub text: String,
}

impl LogLine {
    pub(crate) fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        w.u32(self.conn_id)
            .u8(self.source as u8)
            .u8(self.level as u8)
            .u16(self.dropped)
            .u32(self.uptime_ms)
            .string(&self.text, MAX_LOG_TEXT_BYTES)
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        Ok(Self {
            conn_id: r.u32()?,
            source: read_enum(r, "unknown log source")?,
            level: read_enum(r, "unknown log level")?,
            dropped: r.u16()?,
            uptime_ms: r.u32()?,
            text: r.string(MAX_LOG_TEXT_BYTES)?,
        })
    }
}

/// `EVENT` payload after `conn_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// 1: the AG32 rebooted.
    Ag32Rebooted {
        /// New `boot_id`.
        boot_id: u32,
        /// AG32 reset cause.
        reset_cause: u8,
    },

    /// 2: capture changed without a PC request.
    CaptureState {
        /// New state.
        state: CaptureState,
        /// Capture epoch.
        epoch: u16,
    },

    /// 3: the AG32 reported a capture fault.
    CaptureFault {
        /// AG32 fault code (UART control).
        fault: u8,
        /// Capture epoch.
        epoch: u16,
    },

    /// 4: a camera faulted.
    CameraFault {
        /// Camera index.
        camera: u8,
        /// Camera fault code.
        fault: u8,
    },

    /// 5: configuration changed by someone else; domain 0 capture, 1 device.
    ConfigChanged {
        /// Domain.
        domain: u8,
    },

    /// 6: update progress.
    UpdateProgress(UpdateStatus),

    /// 7: the `DATA_ENCRYPTION` policy changed.
    EncryptionPolicy {
        /// Previous policy.
        previous: u8,
        /// New policy.
        new: u8,
    },

    /// An event number this crate does not know, kept for logging.
    Other {
        /// Event number.
        event: u8,
        /// Event data.
        data: Vec<u8>,
    },
}

impl Event {
    /// The event number on the wire.
    pub fn code(&self) -> u8 {
        match self {
            Self::Ag32Rebooted { .. } => 1,
            Self::CaptureState { .. } => 2,
            Self::CaptureFault { .. } => 3,
            Self::CameraFault { .. } => 4,
            Self::ConfigChanged { .. } => 5,
            Self::UpdateProgress(_) => 6,
            Self::EncryptionPolicy { .. } => 7,
            Self::Other { event, .. } => *event,
        }
    }

    /// The specification's name of the event.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ag32Rebooted { .. } => "AG32_REBOOTED",
            Self::CaptureState { .. } => "CAPTURE_STATE",
            Self::CaptureFault { .. } => "CAPTURE_FAULT",
            Self::CameraFault { .. } => "CAMERA_FAULT",
            Self::ConfigChanged { .. } => "CONFIG_CHANGED",
            Self::UpdateProgress(_) => "UPDATE_PROGRESS",
            Self::EncryptionPolicy { .. } => "ENCRYPTION_POLICY",
            Self::Other { .. } => "UNKNOWN",
        }
    }

    pub(crate) fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        let w = w.u8(self.code());

        Ok(match self {
            Self::Ag32Rebooted {
                boot_id,
                reset_cause,
            } => w.u32(*boot_id).u8(*reset_cause),
            Self::CaptureState { state, epoch } => w.u8(*state as u8).u16(*epoch),
            Self::CaptureFault { fault, epoch } => w.u8(*fault).u16(*epoch),
            Self::CameraFault { camera, fault } => w.u8(*camera).u8(*fault),
            Self::ConfigChanged { domain } => w.u8(*domain),
            Self::UpdateProgress(status) => status.write(w)?,
            Self::EncryptionPolicy { previous, new } => w.u8(*previous).u8(*new),
            Self::Other { data, .. } => w.bytes(data),
        })
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        Ok(match r.u8()? {
            1 => Self::Ag32Rebooted {
                boot_id: r.u32()?,
                reset_cause: r.u8()?,
            },
            2 => Self::CaptureState {
                state: read_capture_state(r)?,
                epoch: r.u16()?,
            },
            3 => Self::CaptureFault {
                fault: r.u8()?,
                epoch: r.u16()?,
            },
            4 => Self::CameraFault {
                camera: r.u8()?,
                fault: r.u8()?,
            },
            5 => Self::ConfigChanged { domain: r.u8()? },
            6 => Self::UpdateProgress(UpdateStatus::read(r)?),
            7 => Self::EncryptionPolicy {
                previous: r.u8()?,
                new: r.u8()?,
            },

            // A newer C5 may send events this PC does not know; keep them.
            event => Self::Other {
                event,
                data: r.rest()?,
            },
        })
    }
}
