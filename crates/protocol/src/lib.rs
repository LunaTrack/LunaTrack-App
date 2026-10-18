//! Wire formats for facial_v2: the AG32 data record (v2) and the PC to ESP32-C5
//! UDP control protocol (v2).
//!
//! # Terminology
//!
//! The client is the PC application and the server is the ESP32-C5. `C2S` means
//! client-to-server (PC to C5) and `S2C` means server-to-client (C5 to PC).
//! Field names defined by the spec keep the device names (`c5_nonce`,
//! `pc_nonce`, `pc_name`).
//!
//! This crate is pure: no I/O, no async. Callers own sockets, timers and
//! persistence. Buffers are read and written with `byteorder` over
//! `std::io::Cursor`. See `spec/v2/` in the repository for the normative
//! documents.

pub mod control;
pub mod crc;
pub mod data;
pub mod sequencer;

pub use control::codec::{
    Auth, C2S, ControlError, Decoded, HandshakeRequest, HandshakeResponse, Header, RequestKind,
    S2C, SessionRequest, decode_c2s, decode_s2c, encode_c2s, encode_s2c, verify_handshake,
    verify_message,
};
pub use control::keys::{
    ConnKey, KeyError, SessionKey, derive_conn_key, derive_session_key, validate_device_key,
};
pub use control::replay::{ReplayVerdict, ReplayWindow};
pub use control::types::*;
pub use crc::{Crc32, crc32_iso_hdlc};
pub use data::{DataError, DataRecord, encode_record};
pub use sequencer::{PushOutcome, Sequencer, SequencerConfig, SequencerEvent, SequencerStats};
