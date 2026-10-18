//! Typed control messages, datagram encoding, decoding and trailer verification.

use hmac::Mac;

use super::keys::{ConnKey, new_mac};
use super::types::{
    CONTROL_HEADER_BYTES, CONTROL_MAGIC, CONTROL_VERSION, CaptureState, ControlType, DeviceId,
    FLAG_MODE, FLAG_NACK, FLAG_RESPONSE, HandshakeMode, MAX_BODY_BYTES, MAX_NAME_BYTES,
    MAX_REASON_TEXT_BYTES, Nonce, ReasonCode, SessionId, TRAILER_BYTES,
};

const LABEL_HANDSHAKE: &[u8] = b"FV2HS";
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
    /// Body longer than 96 bytes.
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
}

/// Session request payload after the `conn_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestKind {
    /// `PING`.
    Ping,
    /// `STATUS`.
    Status,
    /// `CONFIGURE_CAPTURE` with an opaque configuration.
    Configure(Vec<u8>),
    /// `START_CAPTURE`.
    Start,
    /// `STOP_CAPTURE`.
    Stop,
    /// `RESTART_CAPTURE`.
    Restart,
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
    /// Human-readable reason, at most 48 bytes.
    pub reason_text: String,
}

/// Messages sent by the PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PcToC5 {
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

/// Messages sent by the C5.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum C5ToPc {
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
        /// Human-readable reason, at most 48 bytes.
        reason_text: String,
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

#[derive(PartialEq, Eq)]
enum AuthClass {
    Open,
    HandshakeRequest,
    RejectedResponse,
    Connection,
}

struct Frame {
    control_type: ControlType,
    flags: u8,
    class: AuthClass,
    body: Vec<u8>,
}

struct BodyWriter(Vec<u8>);

impl BodyWriter {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn bytes(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    fn u8(self, value: u8) -> Self {
        self.bytes(&[value])
    }

    fn u16(self, value: u16) -> Self {
        self.bytes(&value.to_le_bytes())
    }

    fn u32(self, value: u32) -> Self {
        self.bytes(&value.to_le_bytes())
    }

    fn string(self, value: &str, max: usize) -> Result<Self, ControlError> {
        let len = u8::try_from(value.len())
            .ok()
            .filter(|&len| usize::from(len) <= max);
        match len {
            Some(len) => Ok(self.u8(len).bytes(value.as_bytes())),
            None => Err(ControlError::StringTooLong {
                max,
                actual: value.len(),
            }),
        }
    }
}

impl PcToC5 {
    fn to_frame(&self) -> Result<Frame, ControlError> {
        let body = BodyWriter::new();
        Ok(match self {
            Self::Probe { device_filter } => Frame {
                control_type: ControlType::Probe,
                flags: 0,
                class: AuthClass::Open,
                body: body.bytes(&device_filter.0).0,
            },
            Self::Handshake(req) => Frame {
                control_type: ControlType::Handshake,
                flags: if req.mode == HandshakeMode::Session {
                    FLAG_MODE
                } else {
                    0
                },
                class: AuthClass::HandshakeRequest,
                body: body
                    .bytes(&req.device_id.0)
                    .bytes(&req.c5_nonce.0)
                    .bytes(&req.pc_nonce.0)
                    .bytes(&req.session_id.0)
                    .u16(req.data_port)
                    .string(&req.pc_name, MAX_NAME_BYTES)?
                    .0,
            },
            Self::Session(req) => {
                let (control_type, tail): (_, &[u8]) = match &req.kind {
                    RequestKind::Ping => (ControlType::Ping, &[]),
                    RequestKind::Status => (ControlType::Status, &[]),
                    RequestKind::Configure(config) => (ControlType::ConfigureCapture, config),
                    RequestKind::Start => (ControlType::StartCapture, &[]),
                    RequestKind::Stop => (ControlType::StopCapture, &[]),
                    RequestKind::Restart => (ControlType::RestartCapture, &[]),
                };
                Frame {
                    control_type,
                    flags: 0,
                    class: AuthClass::Connection,
                    body: body.u32(req.conn_id).bytes(tail).0,
                }
            }
        })
    }
}

impl C5ToPc {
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
                    .0,
            },
            Self::Handshake(resp) => Frame {
                control_type: ControlType::Handshake,
                flags: if resp.accepted {
                    FLAG_RESPONSE
                } else {
                    FLAG_RESPONSE | FLAG_NACK
                },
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
                    .string(&resp.reason_text, MAX_REASON_TEXT_BYTES)?
                    .0,
            },
            Self::Pong {
                conn_id,
                capture_state,
                epoch,
            } => Frame {
                control_type: ControlType::Ping,
                flags: FLAG_RESPONSE,
                class: AuthClass::Connection,
                body: body.u32(*conn_id).u8(*capture_state as u8).u16(*epoch).0,
            },
            Self::Ack {
                conn_id,
                request_type,
                result,
            } => Frame {
                control_type: ControlType::Ack,
                flags: FLAG_RESPONSE,
                class: AuthClass::Connection,
                body: body.u32(*conn_id).u8(*request_type as u8).bytes(result).0,
            },
            Self::EpochStarted {
                conn_id,
                request_type,
                epoch,
            } => Frame {
                control_type: ControlType::EpochStarted,
                flags: FLAG_RESPONSE,
                class: AuthClass::Connection,
                body: body.u32(*conn_id).u8(*request_type as u8).u16(*epoch).0,
            },
            Self::Nack {
                conn_id,
                request_type,
                reason,
                reason_text,
            } => Frame {
                control_type: ControlType::Nack,
                flags: FLAG_RESPONSE | FLAG_NACK,
                class: AuthClass::Connection,
                body: body
                    .u32(*conn_id)
                    .u8(*request_type as u8)
                    .u8(*reason as u8)
                    .string(reason_text, MAX_REASON_TEXT_BYTES)?
                    .0,
            },
        })
    }
}

fn finish_frame(
    frame: Frame,
    attempt: u8,
    txid: u32,
    auth: Auth<'_>,
) -> Result<Vec<u8>, ControlError> {
    if attempt == 0 {
        return Err(ControlError::ZeroAttempt);
    }
    if frame.body.len() > MAX_BODY_BYTES {
        return Err(ControlError::BodyTooLong(frame.body.len()));
    }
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
    let mut out = Vec::with_capacity(CONTROL_HEADER_BYTES + frame.body.len() + TRAILER_BYTES);
    out.extend_from_slice(&CONTROL_MAGIC.to_le_bytes());
    out.push(CONTROL_VERSION);
    out.push(frame.control_type as u8);
    out.push(frame.flags);
    out.push(attempt);
    out.extend_from_slice(&txid.to_le_bytes());
    out.extend_from_slice(&(frame.body.len() as u16).to_le_bytes());
    out.extend_from_slice(&frame.body);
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

fn trailer(key: &[u8], label: &[u8], header_and_body: &[u8]) -> [u8; TRAILER_BYTES] {
    let mut mac = new_mac(key);
    mac.update(label);
    mac.update(header_and_body);
    let full = mac.finalize().into_bytes();
    let mut tag = [0u8; TRAILER_BYTES];
    tag.copy_from_slice(&full[..TRAILER_BYTES]);
    tag
}

/// Encodes a PC message. `auth` must match the message: [`Auth::None`] for
/// `PROBE`, [`Auth::Handshake`] for `HANDSHAKE`, [`Auth::Conn`] for session requests.
pub fn encode_pc_to_c5(
    message: &PcToC5,
    attempt: u8,
    txid: u32,
    auth: Auth<'_>,
) -> Result<Vec<u8>, ControlError> {
    finish_frame(message.to_frame()?, attempt, txid, auth)
}

/// Encodes a C5 message. `auth` must match the message: [`Auth::None`] for
/// `DISCOVERY`, [`Auth::Zero`] for a rejected handshake response, [`Auth::Conn`] otherwise.
pub fn encode_c5_to_pc(
    message: &C5ToPc,
    attempt: u8,
    txid: u32,
    auth: Auth<'_>,
) -> Result<Vec<u8>, ControlError> {
    finish_frame(message.to_frame()?, attempt, txid, auth)
}

// ---------------------------------------------------------------------------
// Verification

fn verify(datagram: &[u8], key: &[u8], label: &[u8]) -> bool {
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

struct BodyReader<'a>(&'a [u8]);

impl<'a> BodyReader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ControlError> {
        if self.0.len() < n {
            return Err(ControlError::BadBody("body too short"));
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ControlError> {
        <[u8; N]>::try_from(self.take(N)?).map_err(|_| ControlError::BadBody("body too short"))
    }

    fn u8(&mut self) -> Result<u8, ControlError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, ControlError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, ControlError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn flag(&mut self) -> Result<bool, ControlError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ControlError::BadBody("boolean is not 0 or 1")),
        }
    }

    fn string(&mut self, max: usize) -> Result<String, ControlError> {
        let len = usize::from(self.u8()?);
        if len > max {
            return Err(ControlError::StringTooLong { max, actual: len });
        }
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| ControlError::InvalidUtf8)
    }

    fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.0)
    }

    fn finish(&self) -> Result<(), ControlError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ControlError::BadBody("trailing bytes in body"))
        }
    }
}

type RawFrame<'a> = (Header, &'a [u8], Option<[u8; TRAILER_BYTES]>);

type Rules = fn(ControlType, u8) -> Result<bool, ControlError>;

/// Validation steps 1 to 3. Returns the header, body and raw trailer.
fn parse_frame(datagram: &[u8], rules: Rules) -> Result<RawFrame<'_>, ControlError> {
    if datagram.len() < CONTROL_HEADER_BYTES {
        return Err(ControlError::TooShort);
    }
    let magic = u16::from_le_bytes([datagram[0], datagram[1]]);
    if magic != CONTROL_MAGIC {
        return Err(ControlError::BadMagic(magic));
    }
    if datagram[2] != CONTROL_VERSION {
        return Err(ControlError::BadVersion(datagram[2]));
    }
    let control_type =
        ControlType::try_from(datagram[3]).map_err(|e| ControlError::UnknownType(e.0))?;
    let flags = datagram[4];
    let has_trailer = rules(control_type, flags)?;
    let attempt = datagram[5];
    if attempt == 0 {
        return Err(ControlError::ZeroAttempt);
    }
    let txid = u32::from_le_bytes([datagram[6], datagram[7], datagram[8], datagram[9]]);
    let body_len = usize::from(u16::from_le_bytes([datagram[10], datagram[11]]));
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
    let body = &datagram[CONTROL_HEADER_BYTES..CONTROL_HEADER_BYTES + body_len];
    let trailer = if has_trailer {
        <[u8; TRAILER_BYTES]>::try_from(&datagram[CONTROL_HEADER_BYTES + body_len..]).ok()
    } else {
        None
    };
    Ok((
        Header {
            control_type,
            flags,
            attempt,
            txid,
        },
        body,
        trailer,
    ))
}

fn pc_rules(control_type: ControlType, flags: u8) -> Result<bool, ControlError> {
    use ControlType::*;
    let (allowed_flags, trailer) = match control_type {
        Status | ConfigureCapture | StartCapture | StopCapture | RestartCapture | Ping => (0, true),
        Handshake => (FLAG_MODE, true),
        Probe => (0, false),
        Discovery | Ack | Nack | EpochStarted => {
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

fn c5_rules(control_type: ControlType, flags: u8) -> Result<bool, ControlError> {
    use ControlType::*;
    let (valid, trailer) = match control_type {
        Discovery => (flags == 0, false),
        Handshake => (
            flags == FLAG_RESPONSE || flags == FLAG_RESPONSE | FLAG_NACK,
            true,
        ),
        Ping | Ack | EpochStarted => (flags == FLAG_RESPONSE, true),
        Nack => (flags == FLAG_RESPONSE | FLAG_NACK, true),
        Status | ConfigureCapture | StartCapture | StopCapture | RestartCapture | Probe => {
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

fn request_type(r: &mut BodyReader<'_>) -> Result<ControlType, ControlError> {
    ControlType::try_from(r.u8()?).map_err(|_| ControlError::BadBody("unknown request type"))
}

fn reason(r: &mut BodyReader<'_>) -> Result<ReasonCode, ControlError> {
    ReasonCode::try_from(r.u8()?).map_err(|_| ControlError::BadBody("unknown reason code"))
}

/// Decodes a datagram sent by the PC (validation steps 1 to 4). The trailer is not verified.
pub fn decode_pc_to_c5(datagram: &[u8]) -> Result<Decoded<PcToC5>, ControlError> {
    let (header, body, trailer) = parse_frame(datagram, pc_rules)?;
    let mut r = BodyReader(body);
    let message = match header.control_type {
        ControlType::Probe => PcToC5::Probe {
            device_filter: DeviceId(r.array()?),
        },
        ControlType::Handshake => {
            let mode = if header.flags & FLAG_MODE != 0 {
                HandshakeMode::Session
            } else {
                HandshakeMode::Key
            };
            let device_id = DeviceId(r.array()?);
            let c5_nonce = Nonce(r.array()?);
            let pc_nonce = Nonce(r.array()?);
            let session_id = SessionId(r.array()?);
            let data_port = r.u16()?;
            if data_port == 0 {
                return Err(ControlError::BadBody("data_port is zero"));
            }
            if mode == HandshakeMode::Key && session_id != SessionId::default() {
                return Err(ControlError::BadBody("session_id must be zero in key mode"));
            }
            let pc_name = r.string(MAX_NAME_BYTES)?;
            PcToC5::Handshake(HandshakeRequest {
                mode,
                device_id,
                c5_nonce,
                pc_nonce,
                session_id,
                data_port,
                pc_name,
            })
        }
        control_type => {
            let conn_id = r.u32()?;
            let kind = match control_type {
                ControlType::Ping => RequestKind::Ping,
                ControlType::Status => RequestKind::Status,
                ControlType::ConfigureCapture => RequestKind::Configure(r.rest().to_vec()),
                ControlType::StartCapture => RequestKind::Start,
                ControlType::StopCapture => RequestKind::Stop,
                _ => RequestKind::Restart,
            };
            PcToC5::Session(SessionRequest { conn_id, kind })
        }
    };
    r.finish()?;
    Ok(Decoded {
        header,
        message,
        trailer,
    })
}

/// Decodes a datagram sent by the C5 (validation steps 1 to 4). The trailer is not verified.
pub fn decode_c5_to_pc(datagram: &[u8]) -> Result<Decoded<C5ToPc>, ControlError> {
    let (header, body, trailer) = parse_frame(datagram, c5_rules)?;
    let mut r = BodyReader(body);
    let message = match header.control_type {
        ControlType::Discovery => C5ToPc::Discovery {
            device_id: DeviceId(r.array()?),
            nonce: Nonce(r.array()?),
            active: r.flag()?,
            name: r.string(MAX_NAME_BYTES)?,
        },
        ControlType::Handshake => {
            let accepted = r.flag()?;
            if accepted != (header.flags & FLAG_NACK == 0) {
                return Err(ControlError::BadBody(
                    "accepted does not match the NACK flag",
                ));
            }
            C5ToPc::Handshake(HandshakeResponse {
                accepted,
                reason: reason(&mut r)?,
                session_id: SessionId(r.array()?),
                conn_id: r.u32()?,
                reason_text: r.string(MAX_REASON_TEXT_BYTES)?,
            })
        }
        ControlType::Ping => C5ToPc::Pong {
            conn_id: r.u32()?,
            capture_state: CaptureState::try_from(r.u8()?)
                .map_err(|_| ControlError::BadBody("unknown capture state"))?,
            epoch: r.u16()?,
        },
        ControlType::Ack => C5ToPc::Ack {
            conn_id: r.u32()?,
            request_type: request_type(&mut r)?,
            result: r.rest().to_vec(),
        },
        ControlType::EpochStarted => C5ToPc::EpochStarted {
            conn_id: r.u32()?,
            request_type: request_type(&mut r)?,
            epoch: r.u16()?,
        },
        _ => C5ToPc::Nack {
            conn_id: r.u32()?,
            request_type: request_type(&mut r)?,
            reason: reason(&mut r)?,
            reason_text: r.string(MAX_REASON_TEXT_BYTES)?,
        },
    };
    r.finish()?;
    Ok(Decoded {
        header,
        message,
        trailer,
    })
}
