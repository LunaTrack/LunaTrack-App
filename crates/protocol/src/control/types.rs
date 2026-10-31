//! Control constants, enums and identifiers.

use std::fmt;

/// Datagram magic (`0xC543`, little-endian on the wire).
pub const CONTROL_MAGIC: u16 = 0xC543;
/// Control protocol version.
pub const CONTROL_VERSION: u8 = 2;
/// Header size in bytes.
pub const CONTROL_HEADER_BYTES: usize = 12;
/// Maximum body size in bytes.
pub const MAX_BODY_BYTES: usize = 256;
/// Trailer size in bytes.
pub const TRAILER_BYTES: usize = 16;
/// Maximum `name` / `pc_name` length in bytes.
pub const MAX_NAME_BYTES: usize = 32;
/// Maximum `reason_text` length in bytes.
pub const MAX_REASON_TEXT_BYTES: usize = 48;
/// Maximum length of a firmware identity or update `version` string in bytes.
pub const MAX_IDENTITY_BYTES: usize = 32;
/// Maximum text of one `LOG` part in bytes; a longer line comes in parts.
pub const MAX_LOG_PART_BYTES: usize = 242;
/// Maximum length of a whole log line in bytes, joined from its parts.
pub const MAX_LOG_LINE_BYTES: usize = 512;
/// Maximum record stream bytes in one log chunk (`LOG_READ` result, `LOG_DATA`).
pub const MAX_LOG_CHUNK_DATA_BYTES: usize = 237;

/// Flag: set on every C5 response.
pub const FLAG_RESPONSE: u8 = 0x01;
/// Flag: negative response (with [`FLAG_RESPONSE`]).
pub const FLAG_NACK: u8 = 0x02;
/// Flag: `HANDSHAKE` request uses session mode.
pub const FLAG_MODE: u8 = 0x04;
/// Flag: `HANDSHAKE` request asks for encrypted data records.
pub const FLAG_ENCRYPT_DATA: u8 = 0x08;
/// Flag: `HANDSHAKE` request ends another PC's connection instead of being refused with `IN_USE`.
pub const FLAG_TAKEOVER: u8 = 0x10;

/// `data_flags` bit: the data records of this connection are encrypted.
pub const DATA_FLAG_ENCRYPTED: u8 = 0x01;

/// Confirmation value of `FACTORY_RESET` and of the `CONFIRM` configure entry:
/// the ASCII bytes `CFRM` read as a little-endian u32.
pub const CONFIRM_VALUE: u32 = 0x4D52_4643;

/// A numeric value that does not map to an enum variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown value {0:#04x}")]
pub struct UnknownValue(pub u8);

/// Datagram type byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ControlType {
    /// `STATUS` request.
    Status = 0x02,

    /// `CONFIGURE_CAPTURE` request.
    ConfigureCapture = 0x03,

    /// `START_CAPTURE` request.
    StartCapture = 0x04,

    /// `STOP_CAPTURE` request.
    StopCapture = 0x05,

    /// `RESTART_CAPTURE` request.
    RestartCapture = 0x06,

    /// `CONFIGURE_DEVICE` request.
    ConfigureDevice = 0x07,

    /// `DEVICE_INFO` request.
    DeviceInfo = 0x08,

    /// `DEVICE_ACTION` request.
    DeviceAction = 0x09,

    /// `UPDATE_BEGIN` request.
    UpdateBegin = 0x0A,

    /// `UPDATE_STATUS` request.
    UpdateStatus = 0x0B,

    /// `LOG_READ` request.
    LogRead = 0x0C,

    /// `DISCONNECT` request.
    Disconnect = 0x0D,

    /// `DISCOVERY` announcement.
    Discovery = 0x20,

    /// `HANDSHAKE` request and response.
    Handshake = 0x21,

    /// `PING` request / `PONG` response.
    Ping = 0x22,

    /// `PROBE` request.
    Probe = 0x23,

    /// `ACK` response.
    Ack = 0x80,

    /// `NACK` response.
    Nack = 0x81,

    /// `EPOCH_STARTED` response.
    EpochStarted = 0x82,

    /// Unsolicited `LOG` line.
    Log = 0x83,

    /// Unsolicited `EVENT`.
    Event = 0x84,

    /// Unsolicited `LOG_DATA` chunk of a stored log.
    LogData = 0x85,
}

impl TryFrom<u8> for ControlType {
    type Error = UnknownValue;

    fn try_from(value: u8) -> Result<Self, UnknownValue> {
        // Exhaustive table of defined values; anything else is reported back.
        Ok(match value {
            0x02 => Self::Status,
            0x03 => Self::ConfigureCapture,
            0x04 => Self::StartCapture,
            0x05 => Self::StopCapture,
            0x06 => Self::RestartCapture,
            0x07 => Self::ConfigureDevice,
            0x08 => Self::DeviceInfo,
            0x09 => Self::DeviceAction,
            0x0A => Self::UpdateBegin,
            0x0B => Self::UpdateStatus,
            0x0C => Self::LogRead,
            0x0D => Self::Disconnect,
            0x20 => Self::Discovery,
            0x21 => Self::Handshake,
            0x22 => Self::Ping,
            0x23 => Self::Probe,
            0x80 => Self::Ack,
            0x81 => Self::Nack,
            0x82 => Self::EpochStarted,
            0x83 => Self::Log,
            0x84 => Self::Event,
            0x85 => Self::LogData,
            other => return Err(UnknownValue(other)),
        })
    }
}

impl ControlType {
    /// Short upper-case name for logs: the spec name without the `_CAPTURE`
    /// suffix, so a request and the answer that echoes it read alike.
    pub fn name(self) -> &'static str {
        match self {
            Self::Status => "STATUS",
            Self::ConfigureCapture => "CONFIGURE",
            Self::StartCapture => "START",
            Self::StopCapture => "STOP",
            Self::RestartCapture => "RESTART",
            Self::ConfigureDevice => "CONFIGURE_DEVICE",
            Self::DeviceInfo => "DEVICE_INFO",
            Self::DeviceAction => "DEVICE_ACTION",
            Self::UpdateBegin => "UPDATE_BEGIN",
            Self::UpdateStatus => "UPDATE_STATUS",
            Self::LogRead => "LOG_READ",
            Self::Disconnect => "DISCONNECT",
            Self::Discovery => "DISCOVERY",
            Self::Handshake => "HANDSHAKE",
            Self::Ping => "PING",
            Self::Probe => "PROBE",
            Self::Ack => "ACK",
            Self::Nack => "NACK",
            Self::EpochStarted => "EPOCH_STARTED",
            Self::Log => "LOG",
            Self::Event => "EVENT",
            Self::LogData => "LOG_DATA",
        }
    }
}

/// Reason code in `HANDSHAKE` responses and `NACK`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ReasonCode {
    /// Accepted handshake.
    Ok = 0,

    /// Handshake proof did not verify.
    BadProof = 1,

    /// Session id is not stored on the C5.
    UnknownSession = 2,

    /// `c5_nonce` is stale or already consumed.
    StaleNonce = 3,

    /// `device_id` is not this C5.
    WrongDevice = 4,

    /// Request not supported.
    Unsupported = 5,

    /// Another state change is pending.
    Busy = 6,

    /// The AG32 rejected the command.
    Failed = 7,

    /// The AG32 did not answer.
    Timeout = 8,

    /// Not allowed in the current capture or update state.
    InvalidState = 9,

    /// Bad parameter, value or argument.
    InvalidParam = 10,

    /// Needs `DEBUG_ENABLE` or a confirmation.
    Denied = 11,

    /// An update is in progress.
    UpdateActive = 12,

    /// Another PC holds the connection; the handshake did not set `TAKEOVER`.
    InUse = 13,
}

impl TryFrom<u8> for ReasonCode {
    type Error = UnknownValue;

    fn try_from(value: u8) -> Result<Self, UnknownValue> {
        Ok(match value {
            0 => Self::Ok,
            1 => Self::BadProof,
            2 => Self::UnknownSession,
            3 => Self::StaleNonce,
            4 => Self::WrongDevice,
            5 => Self::Unsupported,
            6 => Self::Busy,
            7 => Self::Failed,
            8 => Self::Timeout,
            9 => Self::InvalidState,
            10 => Self::InvalidParam,
            11 => Self::Denied,
            12 => Self::UpdateActive,
            13 => Self::InUse,
            other => return Err(UnknownValue(other)),
        })
    }
}

impl ReasonCode {
    /// The specification's upper-case name of the code.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::BadProof => "BAD_PROOF",
            Self::UnknownSession => "UNKNOWN_SESSION",
            Self::StaleNonce => "STALE_NONCE",
            Self::WrongDevice => "WRONG_DEVICE",
            Self::Unsupported => "UNSUPPORTED",
            Self::Busy => "BUSY",
            Self::Failed => "FAILED",
            Self::Timeout => "TIMEOUT",
            Self::InvalidState => "INVALID_STATE",
            Self::InvalidParam => "INVALID_PARAM",
            Self::Denied => "DENIED",
            Self::UpdateActive => "UPDATE_ACTIVE",
            Self::InUse => "IN_USE",
        }
    }
}

/// MCU capture state reported in `PONG`, `STATUS` and `EVENT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CaptureState {
    /// Capture stopped.
    Stopped = 0,

    /// Capture starting.
    Starting = 1,

    /// Capture running.
    Running = 2,

    /// Capture stopping.
    Stopping = 3,

    /// Capture faulted.
    Fault = 4,
}

impl TryFrom<u8> for CaptureState {
    type Error = UnknownValue;

    fn try_from(value: u8) -> Result<Self, UnknownValue> {
        Ok(match value {
            0 => Self::Stopped,
            1 => Self::Starting,
            2 => Self::Running,
            3 => Self::Stopping,
            4 => Self::Fault,
            other => return Err(UnknownValue(other)),
        })
    }
}

/// Which credential signs a `HANDSHAKE` request (the `MODE` flag).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandshakeMode {
    /// First pairing; signed with the device key.
    Key,

    /// Reconnect; signed with the stored session key.
    Session,
}

/// Opaque 8-byte C5 identifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DeviceId(pub [u8; 8]);

/// 8-byte pairing session identifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SessionId(pub [u8; 8]);

/// 16-byte random nonce.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Nonce(pub [u8; 16]);

/// Shortened hex of an identifier for log lines: the first two and the last
/// two bytes (`0102..0708`), or all of it when it is only four bytes long.
///
/// Created by [`DeviceId::short`] and [`SessionId::short`]. It never shows the
/// whole value, which keeps session ids out of logs in full.
#[derive(Clone, Copy, Debug)]
pub struct ShortHex<'a>(&'a [u8]);

impl fmt::Display for ShortHex<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = self.0;

        // Four bytes or fewer are already short.
        if bytes.len() <= 4 {
            return bytes.iter().try_for_each(|b| write!(f, "{b:02x}"));
        }

        let (head, tail) = (&bytes[..2], &bytes[bytes.len() - 2..]);
        head.iter().try_for_each(|b| write!(f, "{b:02x}"))?;
        f.write_str("..")?;
        tail.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl DeviceId {
    /// The id as short hex, for logs.
    pub fn short(&self) -> ShortHex<'_> {
        ShortHex(&self.0)
    }
}

impl SessionId {
    /// The id as short hex, for logs.
    pub fn short(&self) -> ShortHex<'_> {
        ShortHex(&self.0)
    }
}
