//! Wire formats for facial_v2: the AG32 data record (v2) and the PC to ESP32-C5
//! UDP control protocol (v2).
//!
//! This crate is pure: no I/O, no async. Callers own sockets, timers and
//! persistence. See `spec/v2/` in the repository for the normative documents.

pub mod continuity;
pub mod control;
pub mod crc;
pub mod data;

pub use continuity::{Continuity, SequenceFault, SequenceFaultKind, StreamContinuity};
pub use control::codec::{
    Auth, C5ToPc, ControlError, Decoded, HandshakeRequest, HandshakeResponse, Header, PcToC5,
    RequestKind, SessionRequest, decode_c5_to_pc, decode_pc_to_c5, encode_c5_to_pc,
    encode_pc_to_c5, verify_handshake, verify_message,
};
pub use control::keys::{
    ConnKey, KeyError, SessionKey, derive_conn_key, derive_session_key, validate_device_key,
};
pub use control::replay::{ReplayVerdict, ReplayWindow};
pub use control::types::*;
pub use crc::{Crc32, crc32_iso_hdlc};
pub use data::{DataError, DataRecord, encode_record};
