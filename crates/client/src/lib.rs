//! PC-side networking core of LunaTrack, with no UI dependency.
//!
//! [`Client`] discovers ESP32-C5 devices, pairs with them, keeps an
//! authenticated control session (`spec/v2/CONTROL_UDP.md`, client side) and
//! decodes the three camera streams (`spec/v2/DATA_RECORD.md`) into frames.
//! A UI layer wraps it: it forwards [`ClientEvent`]s (serde, camelCase) and
//! pulls [`FrameUpdate`]s from [`Client::take_frame_receiver`].
//!
//! # Threading
//!
//! The control plane (discovery, handshakes, requests, pings, session logic)
//! runs as tokio tasks. The data plane runs on dedicated threads because
//! decoding is CPU work: one receiver thread owns the data socket and the
//! reorder front, three workers decode one camera each, and one forwarder
//! paces frames to the UI. See [`receiver`](crate::receiver) for the diagram.
//!
//! Terminology: the client is the PC and the server is the C5.

pub mod config;
pub mod control;
pub mod discovery;
pub mod error;
pub mod events;
pub mod registry;
pub mod session;

mod encryption;
mod firmware;
mod packets;
mod receiver;
mod resume;
mod stored_logs;
mod supervisor;
mod update;
mod util;

pub use config::{ClientConfig, DEFAULT_CONTROL_PORT, DEFAULT_DISCOVERY_PORT, Timing};
pub use encryption::{PolicyOutcome, SessionEntryView};
pub use error::{ClientError, NO_DETAIL, reason_name};
pub use events::{
    CameraStatusView, CaptureView, ClientEvent, ControlStatsView, DeviceEvent, DeviceInfoView,
    DeviceView, FrameTap, FrameUpdate, LeftOutReason, LogLevel, LogLine, SessionState, SessionView,
    StatsView, StatusCountersView, StatusView, StreamStatsView,
};
pub use firmware::{ImageRefusal, firmware_identity, inspect_image};
pub use registry::{
    KnownDevice, Registry, format_device_id, format_session_id, parse_device_id, parse_session_id,
};
pub use session::{Client, RestartOutcome};
pub use update::UpdatePhase;
