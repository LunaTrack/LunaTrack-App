//! Typed control messages, datagram encoding, decoding and trailer verification.
//!
//! # Direction naming
//!
//! The client is the PC application and the server is the ESP32-C5.
//! [`C2S`] is client-to-server (PC to C5) and [`S2C`] is server-to-client
//! (C5 to PC). Field names taken from the spec keep the device names
//! (`c5_nonce`, `pc_nonce`, `pc_name`).
//!
//! # Buffers
//!
//! Datagrams are read with `byteorder::ReadBytesExt` over
//! [`std::io::Cursor`] and written with `byteorder::WriteBytesExt`. A short
//! read on untrusted input becomes a typed [`ControlError`]; writes to a
//! `Vec<u8>` cannot fail.

use std::io::{self, Cursor};

use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use hmac::Mac;

use super::bodies::{Configure, DeviceAction, Event, LogChunk, LogLine, LogRead, UpdateBegin};
use super::keys::{ConnKey, new_mac};
use super::types::{
    CONTROL_HEADER_BYTES, CONTROL_MAGIC, CONTROL_VERSION, CaptureState, ControlType,
    DATA_FLAG_ENCRYPTED, DeviceId, FLAG_ENCRYPT_DATA, FLAG_MODE, FLAG_NACK, FLAG_RESPONSE,
    FLAG_TAKEOVER, HandshakeMode, MAX_BODY_BYTES, MAX_NAME_BYTES, MAX_REASON_TEXT_BYTES, Nonce,
    ReasonCode, SessionId, TRAILER_BYTES,
};
use super::wire::{BodyReader, BodyWriter, infallible};

/// Domain-separation label for `HANDSHAKE` request trailers.
const LABEL_HANDSHAKE: &[u8] = b"FV2HS";

/// Domain-separation label for every other trailer.
const LABEL_MESSAGE: &[u8] = b"FV2MS";

/// Control encoding and decoding failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ControlError {
    /// Datagram shorter than the 12-byte header.
    #[error("datagram shorter than the header")]
    TooShort,

    /// Magic mismatch.
    #[error("bad magic {0:#06x}")]
    BadMagic(u16),

    /// Version mismatch.
    #[error("unsupported control version {0}")]
    BadVersion(u8),

    /// Type byte is not defined.
    #[error("unknown type {0:#04x}")]
    UnknownType(u8),

    /// Type is not valid in this direction.
    #[error("type {0:?} is not valid in this direction")]
    WrongDirection(ControlType),

    /// Flags are not valid for the type and direction.
    #[error("invalid flags {flags:#04x} for {control_type:?}")]
    BadFlags {
        /// Datagram type.
        control_type: ControlType,
        /// Offending flags.
        flags: u8,
    },

    /// Attempt is zero.
    #[error("attempt must be nonzero")]
    ZeroAttempt,

    /// Body longer than 256 bytes.
    #[error("body of {0} bytes exceeds the maximum")]
    BodyTooLong(usize),

    /// Datagram length does not match the body length and trailer presence.
    #[error("datagram length {actual} does not match the expected {expected}")]
    BadLength {
        /// Length implied by the header.
        expected: usize,
        /// Actual datagram length.
        actual: usize,
    },

    /// Body does not have the exact layout of its type.
    #[error("invalid body: {0}")]
    BadBody(&'static str),

    /// A string field is not valid UTF-8.
    #[error("string is not valid UTF-8")]
    InvalidUtf8,

    /// A string is longer than allowed.
    #[error("string of {actual} bytes exceeds the maximum {max}")]
    StringTooLong {
        /// Maximum allowed bytes.
        max: usize,
        /// Actual bytes.
        actual: usize,
    },

    /// The `Auth` choice is not valid for the message.
    #[error("authentication does not match the message")]
    AuthMismatch,
}

/// Decoded datagram header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Datagram type.
    pub control_type: ControlType,

    /// Flags byte.
    pub flags: u8,

    /// Transmission attempt, at least 1.
    pub attempt: u8,

    /// Transaction id.
    pub txid: u32,
}

/// A decoded datagram. The trailer is not verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded<M> {
    /// Header fields.
    pub header: Header,

    /// Typed message.
    pub message: M,

    /// Raw trailer, absent for `DISCOVERY` and `PROBE`.
    pub trailer: Option<[u8; TRAILER_BYTES]>,
}

/// `HANDSHAKE` request body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandshakeRequest {
    /// Key or session mode.
    pub mode: HandshakeMode,

    /// Device being answered.
    pub device_id: DeviceId,

    /// Nonce from the answered `DISCOVERY`.
    pub c5_nonce: Nonce,

    /// Fresh PC nonce.
    pub pc_nonce: Nonce,

    /// Session id; zero in key mode.
    pub session_id: SessionId,

    /// PC data socket port, nonzero.
    pub data_port: u16,

    /// PC name, at most 32 bytes.
    pub pc_name: String,

    /// Asks for encrypted data records (the `ENCRYPT_DATA` flag).
    pub encrypt_data: bool,

    /// Ends another PC's connection (the `TAKEOVER` flag).
    pub takeover: bool,
}

/// Session request payload after the `conn_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestKind {
    /// `PING`.
    Ping,

    /// `STATUS`.
    Status,

    /// `CONFIGURE_CAPTURE`.
    ConfigureCapture(Configure),

    /// `START_CAPTURE`.
    Start,

    /// `STOP_CAPTURE`.
    Stop,

    /// `RESTART_CAPTURE`.
    Restart,

    /// `CONFIGURE_DEVICE`.
    ConfigureDevice(Configure),

    /// `DEVICE_INFO`.
    DeviceInfo,

    /// `DEVICE_ACTION`.
    DeviceAction(DeviceAction),

    /// `UPDATE_BEGIN`.
    UpdateBegin(UpdateBegin),

    /// `UPDATE_STATUS`.
    UpdateStatus,

    /// `LOG_READ`.
    LogRead(LogRead),

    /// `DISCONNECT`.
    Disconnect,
}

impl RequestKind {
    /// The datagram type of the request.
    pub fn control_type(&self) -> ControlType {
        match self {
            Self::Ping => ControlType::Ping,
            Self::Status => ControlType::Status,
            Self::ConfigureCapture(_) => ControlType::ConfigureCapture,
            Self::Start => ControlType::StartCapture,
            Self::Stop => ControlType::StopCapture,
            Self::Restart => ControlType::RestartCapture,
            Self::ConfigureDevice(_) => ControlType::ConfigureDevice,
            Self::DeviceInfo => ControlType::DeviceInfo,
            Self::DeviceAction(_) => ControlType::DeviceAction,
            Self::UpdateBegin(_) => ControlType::UpdateBegin,
            Self::UpdateStatus => ControlType::UpdateStatus,
            Self::LogRead(_) => ControlType::LogRead,
            Self::Disconnect => ControlType::Disconnect,
        }
    }

    /// Whether the request changes state: at most one is outstanding, and the
    /// C5 answers a second one with `BUSY` (Reliability).
    pub fn is_state_changing(&self) -> bool {
        matches!(
            self,
            Self::ConfigureCapture(_)
                | Self::ConfigureDevice(_)
                | Self::Start
                | Self::Stop
                | Self::Restart
                | Self::DeviceAction(_)
                | Self::UpdateBegin(_)
        )
    }
}

/// A session request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRequest {
    /// Active connection id.
    pub conn_id: u32,

    /// Request kind.
    pub kind: RequestKind,
}

/// `HANDSHAKE` response body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandshakeResponse {
    /// Whether the handshake was accepted.
    pub accepted: bool,

    /// Reason code.
    pub reason: ReasonCode,

    /// Session id (zero on reject).
    pub session_id: SessionId,

    /// Connection id (zero on reject).
    pub conn_id: u32,

    /// [`DATA_FLAG_ENCRYPTED`] when the data records of this connection are
    /// encrypted; zero on reject.
    pub data_flags: u8,

    /// Human-readable reason, at most 48 bytes.
    pub reason_text: String,
}

/// Client-to-server messages, sent by the client (the PC application) to the
/// server (the ESP32-C5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum C2S {
    /// `PROBE`.
    Probe {
        /// Device filter; all zero matches any.
        device_filter: DeviceId,
    },

    /// `HANDSHAKE` request.
    Handshake(HandshakeRequest),

    /// Session request.
    Session(SessionRequest),
}

/// Server-to-client messages, sent by the server (the ESP32-C5) to the client
/// (the PC application).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum S2C {
    /// `DISCOVERY`.
    Discovery {
        /// Device id.
        device_id: DeviceId,
        /// Fresh nonce.
        nonce: Nonce,
        /// Whether a PC connection is active.
        active: bool,
        /// C5 name, at most 32 bytes.
        name: String,
    },

    /// `HANDSHAKE` response.
    Handshake(HandshakeResponse),

    /// `PONG`.
    Pong {
        /// Connection id.
        conn_id: u32,
        /// Capture state.
        capture_state: CaptureState,
        /// Capture epoch.
        epoch: u16,
    },

    /// `ACK`.
    Ack {
        /// Connection id.
        conn_id: u32,
        /// Request being acknowledged.
        request_type: ControlType,
        /// Opaque result bytes.
        result: Vec<u8>,
    },

    /// `EPOCH_STARTED`.
    EpochStarted {
        /// Connection id.
        conn_id: u32,
        /// Request that started the epoch.
        request_type: ControlType,
        /// New capture epoch.
        epoch: u16,
    },

    /// `NACK`.
    Nack {
        /// Connection id.
        conn_id: u32,
        /// Request being refused.
        request_type: ControlType,
        /// Reason code.
        reason: ReasonCode,
        /// Index of the offending configure entry, otherwise `0xFF`.
        detail: u8,
        /// Human-readable reason, at most 48 bytes.
        reason_text: String,
    },

    /// Unsolicited `LOG` line.
    Log(LogLine),

    /// Unsolicited `EVENT`.
    Event {
        /// Connection id.
        conn_id: u32,
        /// The event.
        event: Event,
    },

    /// Unsolicited `LOG_DATA`: a chunk of a stored log the C5 pushes after a
    /// handshake.
    LogData {
        /// Connection id.
        conn_id: u32,
        /// The chunk.
        chunk: LogChunk,
    },
}

/// Trailer selection for encoding.
#[derive(Clone, Copy, Debug)]
pub enum Auth<'a> {
    /// No trailer; only `DISCOVERY` and `PROBE`.
    None,

    /// Sixteen zero bytes; only a rejected `HANDSHAKE` response.
    Zero,

    /// Handshake trailer (`FV2HS`) keyed by the device key or session key bytes;
    /// only a `HANDSHAKE` request.
    Handshake(&'a [u8]),

    /// Message trailer (`FV2MS`); everything else.
    Conn(&'a ConnKey),
}

// ---------------------------------------------------------------------------
// Encoding

/// Which kind of trailer a frame requires.
#[derive(PartialEq, Eq)]
enum AuthClass {
    Open,
    HandshakeRequest,
    RejectedResponse,
    Connection,
}

/// A message reduced to header fields and an encoded body, before framing.
struct Frame {
    control_type: ControlType,
    flags: u8,
    class: AuthClass,
    body: Vec<u8>,
}

impl C2S {
    /// Reduces the message to its type, flags, trailer class and body bytes.
    fn to_frame(&self) -> Result<Frame, ControlError> {
        let body = BodyWriter::new();

        Ok(match self {
            Self::Probe { device_filter } => Frame {
                control_type: ControlType::Probe,
                flags: 0,
                class: AuthClass::Open,
                body: body.bytes(&device_filter.0).into_inner(),
            },

            Self::Handshake(req) => Frame {
                control_type: ControlType::Handshake,
                flags: if req.mode == HandshakeMode::Session {
                    FLAG_MODE
                } else {
                    0
                } | if req.encrypt_data {
                    FLAG_ENCRYPT_DATA
                } else {
                    0
                } | if req.takeover { FLAG_TAKEOVER } else { 0 },
                class: AuthClass::HandshakeRequest,
                body: body
                    .bytes(&req.device_id.0)
                    .bytes(&req.c5_nonce.0)
                    .bytes(&req.pc_nonce.0)
                    .bytes(&req.session_id.0)
                    .u16(req.data_port)
                    .string(&req.pc_name, MAX_NAME_BYTES)?
                    .into_inner(),
            },

            Self::Session(req) => {
                // Every session request is a `conn_id` plus the tail of its kind.
                let body = body.u32(req.conn_id);
                let body = match &req.kind {
                    RequestKind::ConfigureCapture(configure)
                    | RequestKind::ConfigureDevice(configure) => configure.write(body)?,
                    RequestKind::DeviceAction(action) => action.write(body),
                    RequestKind::UpdateBegin(update) => update.write(body)?,
                    RequestKind::LogRead(read) => read.write(body),
                    RequestKind::Ping
                    | RequestKind::Status
                    | RequestKind::Start
                    | RequestKind::Stop
                    | RequestKind::Restart
                    | RequestKind::DeviceInfo
                    | RequestKind::UpdateStatus
                    | RequestKind::Disconnect => body,
                };

                Frame {
                    control_type: req.kind.control_type(),
                    flags: 0,
                    class: AuthClass::Connection,
                    body: body.into_inner(),
                }
            }
        })
    }
}

impl S2C {
    /// Reduces the message to its type, flags, trailer class and body bytes.
    fn to_frame(&self) -> Result<Frame, ControlError> {
        let body = BodyWriter::new();

        Ok(match self {
            Self::Discovery {
                device_id,
                nonce,
                active,
                name,
            } => Frame {
                control_type: ControlType::Discovery,
                flags: 0,
                class: AuthClass::Open,
                body: body
                    .bytes(&device_id.0)
                    .bytes(&nonce.0)
                    .u8(u8::from(*active))
                    .string(name, MAX_NAME_BYTES)?
                    .into_inner(),
            },

            Self::Handshake(resp) => Frame {
                control_type: ControlType::Handshake,
                flags: if resp.accepted {
                    FLAG_RESPONSE
                } else {
                    FLAG_RESPONSE | FLAG_NACK
                },
                // A rejection carries a zero trailer because no connection key exists yet.
                class: if resp.accepted {
                    AuthClass::Connection
                } else {
                    AuthClass::RejectedResponse
                },
                body: body
                    .u8(u8::from(resp.accepted))
                    .u8(resp.reason as u8)
                    .bytes(&resp.session_id.0)
                    .u32(resp.conn_id)
                    .u8(resp.data_flags)
                    .string(&resp.reason_text, MAX_REASON_TEXT_BYTES)?
                    .into_inner(),
            },

            Self::Pong {
                conn_id,
                capture_state,
                epoch,
            } => Frame {
                control_type: ControlType::Ping,
                flags: FLAG_RESPONSE,
                class: AuthClass::Connection,
                body: body
                    .u32(*conn_id)
                    .u8(*capture_state as u8)
                    .u16(*epoch)
                    .into_inner(),
            },

            Self::Ack {
                conn_id,
                request_type,
                result,
            } => Frame {
                control_type: ControlType::Ack,
                flags: FLAG_RESPONSE,
                class: AuthClass::Connection,
                body: body
                    .u32(*conn_id)
                    .u8(*request_type as u8)
                    .bytes(result)
                    .into_inner(),
            },

            Self::EpochStarted {
                conn_id,
                request_type,
                epoch,
            } => Frame {
                control_type: ControlType::EpochStarted,
                flags: FLAG_RESPONSE,
                class: AuthClass::Connection,
                body: body
                    .u32(*conn_id)
                    .u8(*request_type as u8)
                    .u16(*epoch)
                    .into_inner(),
            },

            Self::Nack {
                conn_id,
                request_type,
                reason,
                detail,
                reason_text,
            } => Frame {
                control_type: ControlType::Nack,
                flags: FLAG_RESPONSE | FLAG_NACK,
                class: AuthClass::Connection,
                body: body
                    .u32(*conn_id)
                    .u8(*request_type as u8)
                    .u8(*reason as u8)
                    .u8(*detail)
                    .string(reason_text, MAX_REASON_TEXT_BYTES)?
                    .into_inner(),
            },

            // Unsolicited messages are neither responses nor requests: flags 0.
            Self::Log(line) => Frame {
                control_type: ControlType::Log,
                flags: 0,
                class: AuthClass::Connection,
                body: line.write(body)?.into_inner(),
            },

            Self::Event { conn_id, event } => Frame {
                control_type: ControlType::Event,
                flags: 0,
                class: AuthClass::Connection,
                body: event.write(body.u32(*conn_id))?.into_inner(),
            },

            Self::LogData { conn_id, chunk } => Frame {
                control_type: ControlType::LogData,
                flags: 0,
                class: AuthClass::Connection,
                body: chunk.write(body.u32(*conn_id))?.into_inner(),
            },
        })
    }
}

/// Writes the 12-byte header for `frame` into a `Vec<u8>`.
fn write_header(out: &mut Vec<u8>, frame: &Frame, attempt: u8, txid: u32, body_len: u16) {
    infallible(out.write_u16::<LittleEndian>(CONTROL_MAGIC));
    infallible(out.write_u8(CONTROL_VERSION));
    infallible(out.write_u8(frame.control_type as u8));
    infallible(out.write_u8(frame.flags));
    infallible(out.write_u8(attempt));
    infallible(out.write_u32::<LittleEndian>(txid));
    infallible(out.write_u16::<LittleEndian>(body_len));
}

/// Checks the frame against `auth`, then emits header, body and trailer.
fn finish_frame(
    frame: Frame,
    attempt: u8,
    txid: u32,
    auth: Auth<'_>,
) -> Result<Vec<u8>, ControlError> {
    // Reject anything the wire format cannot carry before building bytes.
    if attempt == 0 {
        return Err(ControlError::ZeroAttempt);
    }
    let body_len = u16::try_from(frame.body.len())
        .ok()
        .filter(|&len| usize::from(len) <= MAX_BODY_BYTES)
        .ok_or(ControlError::BodyTooLong(frame.body.len()))?;

    // The caller must pick the trailer the message type requires; a mismatch is
    // a programming error, not something to sign silently.
    let matches = matches!(
        (&frame.class, &auth),
        (AuthClass::Open, Auth::None)
            | (AuthClass::HandshakeRequest, Auth::Handshake(_))
            | (AuthClass::RejectedResponse, Auth::Zero)
            | (AuthClass::Connection, Auth::Conn(_))
    );
    if !matches {
        return Err(ControlError::AuthMismatch);
    }

    // Header and body first: the trailer signs exactly these bytes.
    let mut out = Vec::with_capacity(CONTROL_HEADER_BYTES + frame.body.len() + TRAILER_BYTES);
    write_header(&mut out, &frame, attempt, txid, body_len);
    out.extend_from_slice(&frame.body);

    // Append the trailer for the chosen authentication.
    match auth {
        Auth::None => {}
        Auth::Zero => out.extend_from_slice(&[0; TRAILER_BYTES]),
        Auth::Handshake(credential) => {
            let tag = trailer(credential, LABEL_HANDSHAKE, &out);
            out.extend_from_slice(&tag);
        }
        Auth::Conn(key) => {
            let tag = trailer(key.as_bytes(), LABEL_MESSAGE, &out);
            out.extend_from_slice(&tag);
        }
    }

    Ok(out)
}

/// First 16 bytes of `HMAC-SHA256(key, label || header_and_body)`.
fn trailer(key: &[u8], label: &[u8], header_and_body: &[u8]) -> [u8; TRAILER_BYTES] {
    let mut mac = new_mac(key);
    mac.update(label);
    mac.update(header_and_body);
    let full = mac.finalize().into_bytes();

    let mut tag = [0u8; TRAILER_BYTES];
    tag.copy_from_slice(&full[..TRAILER_BYTES]);
    tag
}

/// Encodes a client message (PC to C5). `auth` must match the message:
/// [`Auth::None`] for `PROBE`, [`Auth::Handshake`] for `HANDSHAKE`,
/// [`Auth::Conn`] for session requests.
pub fn encode_c2s(
    message: &C2S,
    attempt: u8,
    txid: u32,
    auth: Auth<'_>,
) -> Result<Vec<u8>, ControlError> {
    finish_frame(message.to_frame()?, attempt, txid, auth)
}

/// Encodes a server message (C5 to PC). `auth` must match the message:
/// [`Auth::None`] for `DISCOVERY`, [`Auth::Zero`] for a rejected handshake
/// response, [`Auth::Conn`] otherwise.
pub fn encode_s2c(
    message: &S2C,
    attempt: u8,
    txid: u32,
    auth: Auth<'_>,
) -> Result<Vec<u8>, ControlError> {
    finish_frame(message.to_frame()?, attempt, txid, auth)
}

// ---------------------------------------------------------------------------
// Verification

/// Recomputes the truncated HMAC over everything before the trailer and
/// compares it in constant time.
fn verify(datagram: &[u8], key: &[u8], label: &[u8]) -> bool {
    // A datagram too short to hold a header plus trailer can never verify.
    let Some(split) = datagram.len().checked_sub(TRAILER_BYTES) else {
        return false;
    };
    if split < CONTROL_HEADER_BYTES {
        return false;
    }

    let (signed, tag) = datagram.split_at(split);
    let mut mac = new_mac(key);
    mac.update(label);
    mac.update(signed);

    // `verify_truncated_left` compares in constant time.
    mac.verify_truncated_left(tag).is_ok()
}

/// Verifies the trailer of a `HANDSHAKE` request against `credential` (the device
/// key in key mode, the session key bytes in session mode) in constant time.
pub fn verify_handshake(datagram: &[u8], credential: &[u8]) -> bool {
    verify(datagram, credential, LABEL_HANDSHAKE)
}

/// Verifies the message trailer of a datagram against the connection key in constant time.
pub fn verify_message(datagram: &[u8], key: &ConnKey) -> bool {
    verify(datagram, key.as_bytes(), LABEL_MESSAGE)
}

// ---------------------------------------------------------------------------
// Decoding

/// Header, body slice and raw trailer of a framed datagram.
type RawFrame<'a> = (Header, &'a [u8], Option<[u8; TRAILER_BYTES]>);

/// Direction rule: validates the flags for a type and says whether a trailer follows.
type Rules = fn(ControlType, u8) -> Result<bool, ControlError>;

/// Header fields as found on the wire, before validation.
struct RawHeader {
    magic: u16,
    version: u8,
    type_byte: u8,
    flags: u8,
    attempt: u8,
    txid: u32,
    body_len: u16,
}

impl RawHeader {
    fn read(cursor: &mut Cursor<&[u8]>) -> io::Result<Self> {
        Ok(Self {
            magic: cursor.read_u16::<LittleEndian>()?,
            version: cursor.read_u8()?,
            type_byte: cursor.read_u8()?,
            flags: cursor.read_u8()?,
            attempt: cursor.read_u8()?,
            txid: cursor.read_u32::<LittleEndian>()?,
            body_len: cursor.read_u16::<LittleEndian>()?,
        })
    }
}

/// Validation steps 1 to 3. Returns the header, body and raw trailer.
///
/// The trailer is only split off here; the caller verifies it later because
/// the key depends on the decoded content.
fn parse_frame(datagram: &[u8], rules: Rules) -> Result<RawFrame<'_>, ControlError> {
    // Step 1: enough bytes for a header, then read its fields.
    let mut cursor = Cursor::new(datagram);
    let raw = RawHeader::read(&mut cursor).map_err(|_| ControlError::TooShort)?;

    // Step 2: identity and direction rules, in spec order.
    if raw.magic != CONTROL_MAGIC {
        return Err(ControlError::BadMagic(raw.magic));
    }
    if raw.version != CONTROL_VERSION {
        return Err(ControlError::BadVersion(raw.version));
    }
    let control_type =
        ControlType::try_from(raw.type_byte).map_err(|e| ControlError::UnknownType(e.0))?;
    let has_trailer = rules(control_type, raw.flags)?;
    if raw.attempt == 0 {
        return Err(ControlError::ZeroAttempt);
    }

    // Step 3: the declared body length must account for every byte received.
    let body_len = usize::from(raw.body_len);
    if body_len > MAX_BODY_BYTES {
        return Err(ControlError::BodyTooLong(body_len));
    }
    let expected = CONTROL_HEADER_BYTES + body_len + if has_trailer { TRAILER_BYTES } else { 0 };
    if datagram.len() != expected {
        return Err(ControlError::BadLength {
            expected,
            actual: datagram.len(),
        });
    }

    // The length check above makes both slices in range.
    let body = &datagram[CONTROL_HEADER_BYTES..CONTROL_HEADER_BYTES + body_len];
    let trailer = if has_trailer {
        <[u8; TRAILER_BYTES]>::try_from(&datagram[CONTROL_HEADER_BYTES + body_len..]).ok()
    } else {
        None
    };

    Ok((
        Header {
            control_type,
            flags: raw.flags,
            attempt: raw.attempt,
            txid: raw.txid,
        },
        body,
        trailer,
    ))
}

/// Rules for client-to-server datagrams: which types and flags are valid.
fn c2s_rules(control_type: ControlType, flags: u8) -> Result<bool, ControlError> {
    use ControlType::*;

    let (allowed_flags, trailer) = match control_type {
        Status | ConfigureCapture | StartCapture | StopCapture | RestartCapture
        | ConfigureDevice | DeviceInfo | DeviceAction | UpdateBegin | UpdateStatus | LogRead
        | Disconnect | Ping => (0, true),
        Handshake => (FLAG_MODE | FLAG_ENCRYPT_DATA | FLAG_TAKEOVER, true),
        Probe => (0, false),
        Discovery | Ack | Nack | EpochStarted | Log | Event | LogData => {
            return Err(ControlError::WrongDirection(control_type));
        }
    };

    if flags & !allowed_flags != 0 {
        return Err(ControlError::BadFlags {
            control_type,
            flags,
        });
    }

    Ok(trailer)
}

/// Rules for server-to-client datagrams: which types and flags are valid.
fn s2c_rules(control_type: ControlType, flags: u8) -> Result<bool, ControlError> {
    use ControlType::*;

    let (valid, trailer) = match control_type {
        Discovery => (flags == 0, false),
        Handshake => (
            flags == FLAG_RESPONSE || flags == FLAG_RESPONSE | FLAG_NACK,
            true,
        ),
        Ping | Ack | EpochStarted => (flags == FLAG_RESPONSE, true),
        Nack => (flags == FLAG_RESPONSE | FLAG_NACK, true),
        Log | Event | LogData => (flags == 0, true),
        Status | ConfigureCapture | StartCapture | StopCapture | RestartCapture
        | ConfigureDevice | DeviceInfo | DeviceAction | UpdateBegin | UpdateStatus | LogRead
        | Disconnect | Probe => {
            return Err(ControlError::WrongDirection(control_type));
        }
    };

    if valid {
        Ok(trailer)
    } else {
        Err(ControlError::BadFlags {
            control_type,
            flags,
        })
    }
}

/// Reads the echoed request type of a response body.
fn request_type(r: &mut BodyReader<'_>) -> Result<ControlType, ControlError> {
    ControlType::try_from(r.u8()?).map_err(|_| ControlError::BadBody("unknown request type"))
}

/// Reads a reason code.
fn reason(r: &mut BodyReader<'_>) -> Result<ReasonCode, ControlError> {
    ReasonCode::try_from(r.u8()?).map_err(|_| ControlError::BadBody("unknown reason code"))
}

/// Decodes a datagram sent by the client (PC to C5; validation steps 1 to 4).
/// The trailer is not verified.
pub fn decode_c2s(datagram: &[u8]) -> Result<Decoded<C2S>, ControlError> {
    let (header, body, trailer) = parse_frame(datagram, c2s_rules)?;
    let mut r = BodyReader::new(body);

    let message = match header.control_type {
        ControlType::Probe => C2S::Probe {
            device_filter: DeviceId(r.array()?),
        },

        ControlType::Handshake => {
            let mode = if header.flags & FLAG_MODE != 0 {
                HandshakeMode::Session
            } else {
                HandshakeMode::Key
            };

            // Fixed-size identity fields come first, in wire order.
            let device_id = DeviceId(r.array()?);
            let c5_nonce = Nonce(r.array()?);
            let pc_nonce = Nonce(r.array()?);
            let session_id = SessionId(r.array()?);
            let data_port = r.u16()?;

            // Semantic checks that the wire layout alone cannot express.
            if data_port == 0 {
                return Err(ControlError::BadBody("data_port is zero"));
            }
            if mode == HandshakeMode::Key && session_id != SessionId::default() {
                return Err(ControlError::BadBody("session_id must be zero in key mode"));
            }

            let pc_name = r.string(MAX_NAME_BYTES)?;

            C2S::Handshake(HandshakeRequest {
                mode,
                device_id,
                c5_nonce,
                pc_nonce,
                session_id,
                data_port,
                pc_name,
                encrypt_data: header.flags & FLAG_ENCRYPT_DATA != 0,
                takeover: header.flags & FLAG_TAKEOVER != 0,
            })
        }

        // Remaining types are session requests: a `conn_id` plus the tail of its kind.
        control_type => {
            let conn_id = r.u32()?;
            let kind = match control_type {
                ControlType::Ping => RequestKind::Ping,
                ControlType::Status => RequestKind::Status,
                ControlType::ConfigureCapture => {
                    RequestKind::ConfigureCapture(Configure::read(&mut r)?)
                }
                ControlType::StartCapture => RequestKind::Start,
                ControlType::StopCapture => RequestKind::Stop,
                ControlType::RestartCapture => RequestKind::Restart,
                ControlType::ConfigureDevice => {
                    RequestKind::ConfigureDevice(Configure::read(&mut r)?)
                }
                ControlType::DeviceInfo => RequestKind::DeviceInfo,
                ControlType::DeviceAction => RequestKind::DeviceAction(DeviceAction::read(&mut r)?),
                ControlType::UpdateBegin => RequestKind::UpdateBegin(UpdateBegin::read(&mut r)?),
                ControlType::UpdateStatus => RequestKind::UpdateStatus,
                ControlType::LogRead => RequestKind::LogRead(LogRead::read(&mut r)?),
                ControlType::Disconnect => RequestKind::Disconnect,

                // `c2s_rules` already rejected every other type; keep this an
                // error rather than a silent default if the rules ever drift.
                other => return Err(ControlError::WrongDirection(other)),
            };

            C2S::Session(SessionRequest { conn_id, kind })
        }
    };

    // Step 4: the body must be consumed exactly.
    r.finish()?;

    Ok(Decoded {
        header,
        message,
        trailer,
    })
}

/// Decodes a datagram sent by the server (C5 to PC; validation steps 1 to 4).
/// The trailer is not verified.
pub fn decode_s2c(datagram: &[u8]) -> Result<Decoded<S2C>, ControlError> {
    let (header, body, trailer) = parse_frame(datagram, s2c_rules)?;
    let mut r = BodyReader::new(body);

    let message = match header.control_type {
        ControlType::Discovery => S2C::Discovery {
            device_id: DeviceId(r.array()?),
            nonce: Nonce(r.array()?),
            active: r.flag()?,
            name: r.string(MAX_NAME_BYTES)?,
        },

        ControlType::Handshake => {
            let accepted = r.flag()?;

            // The body and the header flag must tell the same story.
            if accepted != (header.flags & FLAG_NACK == 0) {
                return Err(ControlError::BadBody(
                    "accepted does not match the NACK flag",
                ));
            }

            let response = HandshakeResponse {
                accepted,
                reason: reason(&mut r)?,
                session_id: SessionId(r.array()?),
                conn_id: r.u32()?,
                data_flags: r.u8()?,
                reason_text: r.string(MAX_REASON_TEXT_BYTES)?,
            };

            // Only bit 0 is defined, and a rejection carries no flags at all.
            let allowed = if accepted { DATA_FLAG_ENCRYPTED } else { 0 };
            if response.data_flags & !allowed != 0 {
                return Err(ControlError::BadBody("invalid data_flags"));
            }

            S2C::Handshake(response)
        }

        ControlType::Ping => S2C::Pong {
            conn_id: r.u32()?,
            capture_state: CaptureState::try_from(r.u8()?)
                .map_err(|_| ControlError::BadBody("unknown capture state"))?,
            epoch: r.u16()?,
        },

        ControlType::Ack => S2C::Ack {
            conn_id: r.u32()?,
            request_type: request_type(&mut r)?,
            result: r.rest()?,
        },

        ControlType::EpochStarted => S2C::EpochStarted {
            conn_id: r.u32()?,
            request_type: request_type(&mut r)?,
            epoch: r.u16()?,
        },

        ControlType::Nack => S2C::Nack {
            conn_id: r.u32()?,
            request_type: request_type(&mut r)?,
            reason: reason(&mut r)?,
            detail: r.u8()?,
            reason_text: r.string(MAX_REASON_TEXT_BYTES)?,
        },

        ControlType::Log => S2C::Log(LogLine::read(&mut r)?),

        ControlType::Event => S2C::Event {
            conn_id: r.u32()?,
            event: Event::read(&mut r)?,
        },

        ControlType::LogData => S2C::LogData {
            conn_id: r.u32()?,
            chunk: LogChunk::read(&mut r)?,
        },

        // `s2c_rules` already rejected every other type; keep this an error
        // rather than a silent default if the rules ever drift.
        other => return Err(ControlError::WrongDirection(other)),
    };

    // Step 4: the body must be consumed exactly.
    r.finish()?;

    Ok(Decoded {
        header,
        message,
        trailer,
    })
}
