//! The client's error type.

use protocol::ReasonCode;
use serde::{Serialize, Serializer};

/// Everything a [`Client`](crate::Client) call can fail with.
///
/// The `Display` text is short and meant for the UI; the type serializes to
/// that text.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    /// A socket or file operation failed.
    #[error("I/O error: {0}")]
    Io(String),

    /// The device key is not 16 to 64 bytes long.
    #[error("invalid device key: {0}")]
    InvalidKey(String),

    /// No such device is known or discovered.
    #[error("unknown device")]
    UnknownDevice,

    /// The device has no stored session, so it needs its key first.
    #[error("device is not paired")]
    NotPaired,

    /// The call needs an active connection.
    #[error("not connected")]
    NotConnected,

    /// The device did not answer discovery in time.
    #[error("device not found on the network")]
    DeviceNotFound,

    /// The device rejected the handshake. The rejection is unauthenticated, so
    /// it is advisory: nothing stored is changed because of it.
    #[error("handshake rejected: {} ({text})", reason_name(*reason))]
    Rejected {
        /// Reason code from the (unauthenticated) response.
        reason: ReasonCode,
        /// Reason text from the response.
        text: String,
    },

    /// The device refused a request with an authenticated `NACK`.
    #[error("request refused: {} ({text})", reason_name(*reason))]
    Nack {
        /// Reason code of the `NACK`.
        reason: ReasonCode,
        /// Reason text of the `NACK`.
        text: String,
    },

    /// All transmissions went unanswered.
    #[error("no response from the device")]
    Timeout,

    /// The connection ended while the call was waiting.
    #[error("connection closed")]
    Disconnected,

    /// The operation cannot run in the current state.
    #[error("busy: {0}")]
    Busy(&'static str),

    /// The device answered with something the call cannot use.
    #[error("protocol error: {0}")]
    Protocol(String),

    /// The persisted device registry could not be read or written.
    #[error("registry error: {0}")]
    Registry(String),

    /// The client has been shut down.
    #[error("client is shut down")]
    Shutdown,
}

impl ClientError {
    /// The device's reason code, for `Rejected` and `Nack`.
    pub fn reason(&self) -> Option<ReasonCode> {
        match self {
            Self::Rejected { reason, .. } | Self::Nack { reason, .. } => Some(*reason),
            _ => None,
        }
    }
}

impl Serialize for ClientError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// The specification's upper-case name of a reason code.
pub fn reason_name(reason: ReasonCode) -> &'static str {
    match reason {
        ReasonCode::Ok => "OK",
        ReasonCode::BadProof => "BAD_PROOF",
        ReasonCode::UnknownSession => "UNKNOWN_SESSION",
        ReasonCode::StaleNonce => "STALE_NONCE",
        ReasonCode::WrongDevice => "WRONG_DEVICE",
        ReasonCode::Unsupported => "UNSUPPORTED",
        ReasonCode::Busy => "BUSY",
        ReasonCode::Failed => "FAILED",
        ReasonCode::Timeout => "TIMEOUT",
    }
}
