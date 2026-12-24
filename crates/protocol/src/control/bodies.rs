//! Typed bodies of the amended control v2: configure entries, device actions,
//! update requests, `LOG`, `EVENT`, `LOG_READ` and the log chunk of `LOG_DATA`,
//! and the `ACK` results of `STATUS`, `DEVICE_INFO`, `LIST_SESSIONS`,
//! `UPDATE_BEGIN`, `UPDATE_STATUS` and `LOG_READ`.
//!
//! Request tails and unsolicited messages are part of [`C2S`](super::codec::C2S)
//! and [`S2C`](super::codec::S2C). `ACK` results stay opaque bytes in
//! [`S2C::Ack`](super::codec::S2C::Ack); the result types here encode and
//! decode them, because only the request tells which layout applies.

use super::codec::ControlError;
use super::types::{
    CaptureState, DeviceId, MAX_BODY_BYTES, MAX_IDENTITY_BYTES, MAX_LOG_CHUNK_DATA_BYTES,
    MAX_LOG_PART_BYTES, MAX_NAME_BYTES, SessionId, UnknownValue,
};
use super::wire::{BodyReader, BodyWriter};

/// Longest `ACK` result: the body limit less `conn_id` and `request_type`.
const MAX_ACK_RESULT_BYTES: usize = MAX_BODY_BYTES - 4 - 1;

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
    /// Turbo mode: XCLK 27.826 MHz and per-camera frame rate targets (global, stopped).
    pub const TURBO_ENABLE: u8 = 0x04;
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
    /// Turbo frame rate: 0 Standard, else 30 to 200 fps (camera, stopped).
    pub const FPS_TARGET: u8 = 0x22;
    /// Allows `FPS_TARGET` above 60 (camera, stopped).
    pub const FPS_UNLOCK: u8 = 0x23;
    /// Debug access to one sensor register (camera, needs `DEBUG_ENABLE`).
    pub const RAW_REG: u8 = 0x30;
    /// Exposure in effect, microseconds (camera, read-only).
    pub const ACTUAL_EXPOSURE_US: u8 = 0x40;
    /// Gain in effect, 1/16 steps (camera, read-only).
    pub const ACTUAL_GAIN: u8 = 0x41;
    /// Sensor chip id, −1 if absent (camera, read-only).
    pub const CHIP_ID: u8 = 0x42;
    /// Frame rate in effect, 1/100 fps (camera, read-only).
    pub const FRAME_RATE: u8 = 0x43;
    /// Highest turbo frame rate at the current scale and unlock, 1/100 fps (camera, read-only).
    pub const FRAME_RATE_MAX: u8 = 0x44;
    /// Sensor readout: 0 full, 1 window, 2 window with even-row skipping (camera, read-only).
    pub const READOUT_MODE: u8 = 0x45;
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

    /// List the stored sessions, one page at a time.
    ListSessions {
        /// Index of the first entry wanted.
        first: u8,
    },

    /// Remove a session, or every other one when zero.
    RevokeSession(SessionId),

    /// Confirm that the PC holds a pushed log area of this generation, so the
    /// C5 stops pushing it.
    LogDelivered {
        /// The area.
        area: LogArea,
        /// Its generation.
        generation: u32,
    },

    /// Arm (or disarm) the one-shot flash recording of the next boot.
    RecordNextBoot {
        /// `true` arms, `false` disarms.
        arm: bool,
    },

    /// Erase the fault history, the recording, the previous boot log and the
    /// delivered marks; `confirm` must be [`CONFIRM_VALUE`](super::types::CONFIRM_VALUE).
    ClearLogs {
        /// Confirmation value.
        confirm: u32,
    },

    /// Crash the C5 on purpose to test the fault history; needs `DEBUG_ENABLE`.
    TestFault(FaultTest),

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
            Self::ListSessions { .. } => 5,
            Self::RevokeSession(_) => 6,
            Self::LogDelivered { .. } => 7,
            Self::RecordNextBoot { .. } => 8,
            Self::ClearLogs { .. } => 9,
            Self::TestFault(_) => 10,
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
            Self::ListSessions { .. } => "LIST_SESSIONS",
            Self::RevokeSession(_) => "REVOKE_SESSION",
            Self::LogDelivered { .. } => "LOG_DELIVERED",
            Self::RecordNextBoot { .. } => "RECORD_NEXT_BOOT",
            Self::ClearLogs { .. } => "CLEAR_LOGS",
            Self::TestFault(_) => "TEST_FAULT",
            Self::Other { .. } => "UNKNOWN",
        }
    }

    pub(crate) fn write(&self, w: BodyWriter) -> BodyWriter {
        let w = w.u8(self.code());

        match self {
            Self::FactoryReset { confirm } => w.u32(*confirm),
            Self::RevokeSession(session_id) => w.bytes(&session_id.0),
            Self::LogDelivered { area, generation } => w.u8(*area as u8).u32(*generation),
            Self::RecordNextBoot { arm } => w.u8(u8::from(*arm)),
            Self::ListSessions { first } => w.u8(*first),
            Self::ClearLogs { confirm } => w.u32(*confirm),
            Self::TestFault(kind) => w.u8(*kind as u8),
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
            5 => Self::ListSessions { first: r.u8()? },
            6 => Self::RevokeSession(SessionId(r.array()?)),
            7 => Self::LogDelivered {
                area: read_enum(r, "unknown log area")?,
                generation: r.u32()?,
            },
            8 => Self::RecordNextBoot { arm: r.flag()? },
            9 => Self::ClearLogs { confirm: r.u32()? },
            10 => Self::TestFault(read_enum(r, "unknown test fault")?),

            // Unknown actions still parse, so the C5 can answer UNSUPPORTED.
            action => Self::Other {
                action,
                args: r.rest()?,
            },
        })
    }
}

/// One stored session in the `LIST_SESSIONS` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionEntry {
    /// Session id.
    pub session_id: SessionId,

    /// Seconds since its last handshake.
    pub idle_s: u32,

    /// Whether it is the session of the asking connection.
    pub current: bool,

    /// The name in its last handshake; empty when that is not known.
    pub pc_name: String,
}

impl SessionEntry {
    /// Bytes of the entry on the wire.
    fn wire_bytes(&self) -> usize {
        8 + 4 + 1 + 1 + self.pc_name.len()
    }
}

/// `LIST_SESSIONS` result: one page of the stored sessions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionPage {
    /// All stored sessions, in every page.
    pub total: u8,

    /// The entries of this page.
    pub entries: Vec<SessionEntry>,
}

impl SessionPage {
    /// The page of `all` that starts at `first` and holds as many whole entries
    /// as fit an `ACK` result.
    pub fn of(all: &[SessionEntry], first: u8) -> Result<Self, ControlError> {
        let total =
            u8::try_from(all.len()).map_err(|_| ControlError::BadBody("more than 255 sessions"))?;

        let mut used = 2;
        let entries = all
            .iter()
            .skip(usize::from(first))
            .take_while(|entry| {
                used += entry.wire_bytes();
                used <= MAX_ACK_RESULT_BYTES
            })
            .cloned()
            .collect();

        Ok(Self { total, entries })
    }

    /// Encodes the result.
    pub fn encode(&self) -> Result<Vec<u8>, ControlError> {
        let count = u8::try_from(self.entries.len())
            .map_err(|_| ControlError::BadBody("more than 255 sessions"))?;

        let mut w = BodyWriter::new().u8(self.total).u8(count);
        for entry in &self.entries {
            w = w
                .bytes(&entry.session_id.0)
                .u32(entry.idle_s)
                .u8(u8::from(entry.current))
                .string(&entry.pc_name, MAX_NAME_BYTES)?;
        }
        Ok(w.into_inner())
    }

    /// Decodes the result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, |r| {
            let total = r.u8()?;
            let count = r.u8()?;
            let entries = (0..count)
                .map(|_| {
                    Ok(SessionEntry {
                        session_id: SessionId(r.array()?),
                        idle_s: r.u32()?,
                        current: r.flag()?,
                        pc_name: r.string(MAX_NAME_BYTES)?,
                    })
                })
                .collect::<Result<_, ControlError>>()?;
            Ok(Self { total, entries })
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
/// Camera status bit: the AG32 is setting the sensor up again.
pub const CAMERA_RECONNECTING: u8 = 0x08;

/// The camera fault code in a camera status byte, or `None` without a fault.
/// Firmware from before the reconnection leaves the code 0.
pub fn camera_fault_code(status: u8) -> Option<u8> {
    (status & CAMERA_FAULT != 0).then_some((status >> 4) & 0x07)
}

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
        /// The last boot ended in a panic.
        Panic = 8 => "panic",
        /// The last boot ended in a watchdog reset.
        Watchdog = 9 => "watchdog reset",
        /// The last boot ended in a brownout.
        Brownout = 10 => "brownout",
    }
}

/// Log flag: a recording is armed for the next boot.
pub const LOG_RECORDING_ARMED: u8 = 0x01;
/// Log flag: this boot is being recorded to flash.
pub const LOG_RECORDING_NOW: u8 = 0x02;
/// Log flag: a recording of an earlier boot is stored.
pub const LOG_RECORDING_STORED: u8 = 0x04;
/// Log flag: the recording area is full.
pub const LOG_RECORDING_FULL: u8 = 0x08;
/// Log flag: the recording area is being erased.
pub const LOG_RECORDING_ERASING: u8 = 0x10;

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
    /// Number of this C5 boot; it never restarts, so it names the boot's logs.
    pub boot_number: u32,
    /// `LOG_RECORDING_*` flags.
    pub log_flags: u8,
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
            .u32(self.boot_number)
            .u8(self.log_flags)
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
                boot_number: r.u32()?,
                log_flags: r.u8()?,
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

/// `part` bit: more parts of the line follow.
pub const LOG_PART_MORE: u8 = 0x80;
/// `part` bits: the part index from 0.
pub const LOG_PART_INDEX: u8 = 0x7F;

/// `LOG` body: one part of a line. A line longer than one body comes as
/// consecutive parts that repeat the line fields; the client joins the texts
/// before decoding them as UTF-8.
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
    /// [`LOG_PART_INDEX`] and [`LOG_PART_MORE`]; 0 for a line in one part.
    pub part: u8,
    /// Text of this part, at most 242 bytes, without a line terminator. Raw
    /// bytes: a part may end inside a UTF-8 character.
    pub text: Vec<u8>,
}

impl LogLine {
    /// Index of this part, from 0.
    pub fn part_index(&self) -> u8 {
        self.part & LOG_PART_INDEX
    }

    /// Whether more parts of the line follow.
    pub fn more_parts(&self) -> bool {
        self.part & LOG_PART_MORE != 0
    }

    pub(crate) fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        w.u32(self.conn_id)
            .u8(self.source as u8)
            .u8(self.level as u8)
            .u16(self.dropped)
            .u32(self.uptime_ms)
            .u8(self.part)
            .short_bytes(&self.text, MAX_LOG_PART_BYTES)
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        Ok(Self {
            conn_id: r.u32()?,
            source: read_enum(r, "unknown log source")?,
            level: read_enum(r, "unknown log level")?,
            dropped: r.u16()?,
            uptime_ms: r.u32()?,
            part: r.u8()?,
            text: r.short_bytes(MAX_LOG_PART_BYTES)?,
        })
    }
}

wire_enum! {
    /// A stored log, as `LOG_READ` and `LOG_DATA` name it.
    pub enum LogArea {
        /// The last 32 faults.
        Faults = 0 => "faults",
        /// The one-shot flash recording of a boot.
        Recording = 1 => "recording",
        /// The log of the boot before this one.
        PreviousBoot = 2 => "previous boot",
        /// The log of this boot so far.
        CurrentBoot = 3 => "this boot",
    }
}

wire_enum! {
    /// What `TEST_FAULT` does.
    pub enum FaultTest {
        /// An illegal instruction: a panic.
        Panic = 0 => "panic",
        /// Interrupts blocked until the interrupt watchdog resets the C5.
        Watchdog = 1 => "watchdog",
    }
}

/// `LOG_READ` body after `conn_id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogRead {
    /// The area.
    pub area: LogArea,
    /// Generation to read, 0 for whatever the area holds now.
    pub generation: u32,
    /// Offset in the area's record stream.
    pub offset: u32,
}

impl LogRead {
    pub(crate) fn write(&self, w: BodyWriter) -> BodyWriter {
        w.u8(self.area as u8).u32(self.generation).u32(self.offset)
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        Ok(Self {
            area: read_enum(r, "unknown log area")?,
            generation: r.u32()?,
            offset: r.u32()?,
        })
    }
}

/// Log chunk `flags` bit: the chunk reaches the end of the area as it is now.
const LOG_CHUNK_END: u8 = 0x01;

/// Log chunk: the `ACK` result of `LOG_READ` and the body of `LOG_DATA` after
/// `conn_id`. Its data may end inside a record; the next chunk continues it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogChunk {
    /// The area.
    pub area: LogArea,
    /// Whether the chunk reaches the end of the area as it is now.
    pub end: bool,
    /// Generation of the area.
    pub generation: u32,
    /// Offset of the first data byte.
    pub offset: u32,
    /// End offset of the area as it is now.
    pub total: u32,
    /// Record stream bytes, at most 237.
    pub data: Vec<u8>,
}

impl LogChunk {
    /// Encodes the chunk, as a `LOG_READ` result.
    pub fn encode(&self) -> Result<Vec<u8>, ControlError> {
        Ok(self.write(BodyWriter::new())?.into_inner())
    }

    /// Decodes a `LOG_READ` result.
    pub fn decode(bytes: &[u8]) -> Result<Self, ControlError> {
        decode_whole(bytes, Self::read)
    }

    pub(crate) fn write(&self, w: BodyWriter) -> Result<BodyWriter, ControlError> {
        if self.data.len() > MAX_LOG_CHUNK_DATA_BYTES {
            return Err(ControlError::BadBody("log chunk longer than 237 bytes"));
        }
        Ok(w.u8(self.area as u8)
            .u8(if self.end { LOG_CHUNK_END } else { 0 })
            .u32(self.generation)
            .u32(self.offset)
            .u32(self.total)
            .bytes(&self.data))
    }

    pub(crate) fn read(r: &mut BodyReader<'_>) -> Result<Self, ControlError> {
        let area = read_enum(r, "unknown log area")?;
        let flags = r.u8()?;

        // Only bit 0 is defined.
        if flags & !LOG_CHUNK_END != 0 {
            return Err(ControlError::BadBody("invalid log chunk flags"));
        }

        let generation = r.u32()?;
        let offset = r.u32()?;
        let total = r.u32()?;
        let data = r.rest()?;
        if data.len() > MAX_LOG_CHUNK_DATA_BYTES {
            return Err(ControlError::BadBody("log chunk longer than 237 bytes"));
        }

        Ok(Self {
            area,
            end: flags & LOG_CHUNK_END != 0,
            generation,
            offset,
            total,
            data,
        })
    }
}

wire_enum! {
    /// Why the C5 ends a connection (`CONNECTION_ENDING`).
    pub enum EndingReason {
        /// Another PC's handshake set `TAKEOVER`; the event names it.
        TakenOver = 1 => "TAKEN_OVER",
        /// The C5 restarts after a restarting `DEVICE_ACTION`.
        Restart = 2 => "RESTART",
        /// An encrypted connection must not go on under its data key.
        Rekey = 3 => "REKEY",
        /// 5 s without a verified session packet.
        Idle = 4 => "IDLE",
        /// A handshake with this connection's session from another endpoint.
        Replaced = 5 => "REPLACED",
    }
}

impl EndingReason {
    /// Maps a wire value, treating an unknown one like `IDLE` as the spec says.
    pub fn from_wire(value: u8) -> Self {
        Self::try_from(value).unwrap_or(Self::Idle)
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

    /// 8: the C5 is ending this connection.
    ConnectionEnding {
        /// Raw reason; see [`EndingReason`]. An unknown value is handled like `IDLE`.
        reason: u8,
        /// The new PC's name for `TAKEN_OVER`, empty otherwise.
        pc_name: String,
    },

    /// 9: the AG32's drift watchdog lengthened a camera's row, so its frame
    /// rate may be lower than its target.
    CameraTimingMargin {
        /// Camera index.
        camera: u8,
        /// Horizontal blanking now in effect, pixel clocks.
        hblank: u16,
        /// How many margin steps the camera has had since boot.
        steps: u8,
    },

    /// 10: a camera left capture and is being set up again, or it is back.
    CameraReconnect {
        /// Camera index.
        camera: u8,
        /// 1 being set up again, 0 delivers data again.
        state: u8,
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
            Self::ConnectionEnding { .. } => 8,
            Self::CameraTimingMargin { .. } => 9,
            Self::CameraReconnect { .. } => 10,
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
            Self::ConnectionEnding { .. } => "CONNECTION_ENDING",
            Self::CameraTimingMargin { .. } => "CAMERA_TIMING_MARGIN",
            Self::CameraReconnect { .. } => "CAMERA_RECONNECT",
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
            Self::ConnectionEnding { reason, pc_name } => {
                w.u8(*reason).string(pc_name, MAX_NAME_BYTES)?
            }
            Self::CameraTimingMargin {
                camera,
                hblank,
                steps,
            } => w.u8(*camera).u16(*hblank).u8(*steps),
            Self::CameraReconnect { camera, state } => w.u8(*camera).u8(*state),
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
            8 => Self::ConnectionEnding {
                reason: r.u8()?,
                pc_name: r.string(MAX_NAME_BYTES)?,
            },
            9 => Self::CameraTimingMargin {
                camera: r.u8()?,
                hblank: r.u16()?,
                steps: r.u8()?,
            },
            10 => Self::CameraReconnect {
                camera: r.u8()?,
                state: r.u8()?,
            },

            // A newer C5 may send events this PC does not know; keep them.
            event => Self::Other {
                event,
                data: r.rest()?,
            },
        })
    }
}
