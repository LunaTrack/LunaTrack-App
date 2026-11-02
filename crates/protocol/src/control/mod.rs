//! PC to ESP32-C5 UDP control, version 2 (`spec/v2/CONTROL_UDP.md`).
//!
//! Client = PC application, server = ESP32-C5; see [`codec`] for the `C2S` and
//! `S2C` naming.

pub mod bodies;
pub mod codec;
pub mod keys;
pub mod params;
pub mod records;
pub mod replay;
mod summary;
pub mod types;
mod wire;
