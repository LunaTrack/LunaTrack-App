//! Wire formats for LunaTrack: the AG32 data record (v2) with its optional
//! encryption, and the PC to ESP32-C5 UDP control protocol (v2, as amended on
//! 2026-10-25).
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

pub use control::bodies::{
    CAMERA_CONFIGURED, CAMERA_FAULT, CAMERA_PRESENT, CAMERA_RECONNECTING, ConfigEntry, ConfigOp,
    Configure, DeviceAction, DeviceInfo, EndingReason, Event, FaultCode, FaultTest,
    IMAGE_AG32_PROGRAMMED, IMAGE_PROBE_ACTIVE, IMAGE_ROLLED_BACK, IMAGE_TRIAL, LOG_PART_INDEX,
    LOG_PART_MORE, LOG_RECORDING_ARMED, LOG_RECORDING_ERASING, LOG_RECORDING_FULL,
    LOG_RECORDING_NOW, LOG_RECORDING_STORED, LogArea, LogChunk, LogLevel, LogLine, LogRead,
    LogSource, PARAM_WILDCARD, SessionEntry, SessionPage, StatusResult, TARGET_GLOBAL,
    TARGET_STRING, UpdateBegin, UpdateError, UpdateState, UpdateStatus, UpdateTicket,
    camera_fault_code, capture_param, device_param,
};
pub use control::codec::{
    Auth, C2S, ControlError, Decoded, HandshakeRequest, HandshakeResponse, Header, RequestKind,
    S2C, SessionRequest, decode_c2s, decode_s2c, encode_c2s, encode_s2c, verify_handshake,
    verify_message,
};
pub use control::keys::{
    ConnKey, DEVICE_KEY_LEN, DataKey, KeyError, SessionKey, derive_conn_key, derive_data_key,
    derive_session_key, validate_device_key,
};
pub use control::params::{CAPTURE_PARAMS, DEVICE_PARAMS, Kind as ParamKind, ParamDef};
pub use control::records::{LogRecord, RECORD_HEADER_BYTES, parse_records};
pub use control::replay::{ReplayVerdict, ReplayWindow};
pub use control::types::*;
pub use crc::{Crc32, crc32_iso_hdlc};
pub use data::{DataError, DataRecord, decrypt_record, encode_record, encrypt_record};
pub use sequencer::{PushOutcome, Sequencer, SequencerConfig, SequencerEvent, SequencerStats};
