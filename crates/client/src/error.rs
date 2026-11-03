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

    /// Another PC holds the device (`IN_USE`). The refusal and so the name are
    /// unauthenticated; connecting with `takeover` ends the other connection.
    #[error("device in use by {holder:?} (unverified)")]
    InUse {
        /// The holder's `pc_name`, from the refusal.
        holder: String,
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
        "the device did not enable data encryption; connect without encryption or turn its encryption on from another PC"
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
    /// The error in words for someone who has not read the protocol. `Display`
    /// keeps the protocol's names, for logs.
    pub fn user_text(&self) -> String {
        match self {
            Self::Io(text) => format!("network or file error: {text}"),
            Self::Rejected { reason, .. } => {
                format!(
                    "the device refused the connection: {}",
                    refusal_words(*reason)
                )
            }
            Self::Nack { reason, .. } => refusal_words(*reason).to_owned(),
            Self::Disconnected => "the connection ended".to_owned(),
            Self::Busy(why) => (*why).to_owned(),
            Self::Protocol(_) => {
                "the device gave an answer LunaTrack does not understand".to_owned()
            }
            Self::Registry(text) => format!("cannot read or save the paired devices: {text}"),
            Self::Shutdown => "LunaTrack is closing".to_owned(),
            other => other.to_string(),
        }
    }

    /// The device's reason code, for `Rejected`, `InUse` and `Nack`.
    pub fn reason(&self) -> Option<ReasonCode> {
        match self {
            Self::Rejected { reason, .. } | Self::Nack { reason, .. } => Some(*reason),
            Self::InUse { .. } => Some(ReasonCode::InUse),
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
fn refusal_words(reason: ReasonCode) -> &'static str {
    match reason {
        ReasonCode::Ok => "the device gave no reason",
        ReasonCode::BadProof => "the device key or the stored pairing does not match; pair again",
        ReasonCode::UnknownSession => "the device no longer knows this PC; pair again",
        ReasonCode::StaleNonce => "the attempt took too long; try again",
        ReasonCode::WrongDevice => "a different device answered",
        ReasonCode::Unsupported => {
            "the device does not support this; its firmware may be out of date"
        }
        ReasonCode::Busy => "the device is busy; try again",
        ReasonCode::Failed => "the device could not do this",
        ReasonCode::Timeout => "the device timed out",
        ReasonCode::InvalidState => "the device cannot do this right now",
        ReasonCode::InvalidParam => "the device does not accept this value",
        ReasonCode::Denied => "the device does not allow this",
        ReasonCode::UpdateActive => {
            "a firmware update or its self-test is running; try again when it is over"
        }
        ReasonCode::InUse => "another PC is using the device",
    }
}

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

    #[test]
    fn user_text_uses_no_protocol_names() {
        // Property: whatever the device refuses with, the user reads no reason
        // code, while the log keeps it through `Display`.
        for code in 0..=13 {
            let reason = ReasonCode::try_from(code).expect("a known reason code");
            let error = ClientError::Nack {
                reason,
                detail: 2,
                text: "out of range".to_owned(),
            };

            assert!(!error.user_text().contains(reason.name()));
            assert!(error.to_string().contains(reason.name()));
        }
    }

    #[test]
    fn user_text_keeps_the_prefixes_the_ui_matches() {
        // Property: isInUseError and isEncryptionRefusedError in
        // src/lib/api/commands.ts still recognize these two.
        let in_use = ClientError::InUse {
            holder: "other-pc".to_owned(),
        };

        assert!(in_use.user_text().starts_with("device in use by "));
        assert!(
            ClientError::EncryptionNotEnabled
                .user_text()
                .starts_with("the device did not enable data encryption")
        );
    }

    #[test]
    fn in_use_message_starts_with_the_prefix_the_ui_matches() {
        // Property: the UI tells the IN_USE refusal from other failures by this
        // prefix (isInUseError in src/lib/api/commands.ts).
        let error = ClientError::InUse {
            holder: "other-pc".to_owned(),
        };

        assert_eq!(
            error.to_string(),
            "device in use by \"other-pc\" (unverified)"
        );
        assert!(error.to_string().starts_with("device in use by "));
    }
}
