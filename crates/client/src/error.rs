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

    /// The device key is not 16 to 63 bytes long.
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
    #[error("request refused: {} ({text}){}", reason_name(*reason), entry_suffix(*detail))]
    Nack {
        /// Reason code of the `NACK`.
        reason: ReasonCode,
        /// Index of the offending configure entry, otherwise `0xFF`.
        detail: u8,
        /// Reason text of the `NACK`.
        text: String,
    },

    /// All transmissions went unanswered.
    #[error("no response from the device")]
    Timeout,

    /// The connection ended while the call was waiting.
    #[error("connection closed")]
    Disconnected,

    /// The device answered a request for encrypted data with plaintext, so the
    /// connection was not used.
    #[error(
        "the device did not enable data encryption; turn off encrypt_data or raise DATA_ENCRYPTION on the device"
    )]
    EncryptionNotEnabled,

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
    reason.name()
}

/// The `NACK` detail value that names no configure entry.
pub const NO_DETAIL: u8 = 0xFF;

/// `, entry N` when a `NACK` names a configure entry, else nothing.
fn entry_suffix(detail: u8) -> String {
    if detail == NO_DETAIL {
        String::new()
    } else {
        format!(", entry {detail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nack_message_names_the_configure_entry() {
        // Property: a NACK detail other than 0xFF shows as `entry N`.
        let mut error = ClientError::Nack {
            reason: ReasonCode::InvalidParam,
            detail: 2,
            text: "out of range".to_owned(),
        };
        assert_eq!(
            error.to_string(),
            "request refused: INVALID_PARAM (out of range), entry 2"
        );

        error = ClientError::Nack {
            reason: ReasonCode::Busy,
            detail: NO_DETAIL,
            text: "pending".to_owned(),
        };
        assert_eq!(error.to_string(), "request refused: BUSY (pending)");
    }
}
