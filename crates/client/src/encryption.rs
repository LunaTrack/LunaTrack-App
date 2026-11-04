//! The encryption policy of the device together with what this PC requires
//! from it, and the views of the session list.

use protocol::{CONFIRM_VALUE, ConfigEntry, ConfigOp, Configure, DeviceId, SessionEntry};
use protocol::{TARGET_GLOBAL, device_param};
use serde::Serialize;

use crate::error::ClientError;
use crate::events::{CaptureView, LogLevel, SessionState};
use crate::registry::format_session_id;
use crate::session::{Attempt, Client};
use crate::util::lock;

/// How a change of the encryption policy ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyOutcome {
    /// The connection was replaced, so it follows the new policy.
    pub reconnected: bool,

    /// Capture is running, so the new policy waits for the next connection.
    pub next_connection: bool,

    /// Why the connection did not come back after the change.
    pub reconnect_error: Option<String>,
}

/// One session stored on the device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionEntryView {
    /// Session id as 16 hex digits.
    pub session_id: String,

    /// Seconds since its last handshake.
    pub idle_s: u32,

    /// Whether it is the session of this connection.
    pub current: bool,

    /// The name in its last handshake; empty when that is not known.
    pub pc_name: String,
}

impl From<&SessionEntry> for SessionEntryView {
    fn from(entry: &SessionEntry) -> Self {
        Self {
            session_id: format_session_id(&entry.session_id),
            idle_s: entry.idle_s,
            current: entry.current,
            pc_name: entry.pc_name.clone(),
        }
    }
}

impl Client {
    /// Sets and saves `DATA_ENCRYPTION`, and makes this PC require encryption
    /// from the device unless the new policy is off. The connection follows at
    /// once if it has to change and capture is stopped.
    ///
    /// `lowering_confirmed` says the user agreed to lowering it. Without that
    /// the device refuses a lowering, whatever a form showed as the policy.
    ///
    /// When saving fails the device goes back to its previous policy, since a
    /// value only in effect would not survive its next restart.
    pub async fn set_encryption_policy(
        &self,
        policy: u8,
        lowering_confirmed: bool,
    ) -> Result<PolicyOutcome, ClientError> {
        // Automatic connection stays out of this, whose last step reconnects.
        let op = self.inner.op_lock.lock().await;

        let device = self.active_device().ok_or(ClientError::NotConnected)?;
        let previous = self.read_policy().await?;

        self.write_policy(policy, lowering_confirmed && policy < previous)
            .await?;

        if let Err(error) = self.save_policy().await {
            // Only the answer may have been lost, so the old value is saved too.
            let undone = match self.write_policy(previous, previous < policy).await {
                Ok(()) => self.save_policy().await,
                Err(undo) => Err(undo),
            };

            if let Err(undo) = undone {
                self.inner.log(
                    LogLevel::Warn,
                    format!("cannot restore the encryption policy: {undo}"),
                );
            }

            return Err(error);
        }

        let required = policy != 0;

        lock(&self.inner.registry).set_encrypt_data(&device, required)?;
        self.inner.publish_devices();

        let session = self.inner.session_view();

        if session.encrypted == required {
            return Ok(PolicyOutcome {
                reconnected: false,
                next_connection: false,
                reconnect_error: None,
            });
        }

        let stopped = matches!(
            session.state,
            SessionState::Connected {
                capture: CaptureView::Stopped,
                ..
            }
        );

        if !stopped {
            return Ok(PolicyOutcome {
                reconnected: false,
                next_connection: true,
                reconnect_error: None,
            });
        }

        self.inner.disconnect_locked(&op).await;
        lock(&self.inner.session).suppressed.remove(&device);

        let result = self
            .inner
            .establish(&op, device, Attempt::default(), false, false)
            .await;

        Ok(PolicyOutcome {
            reconnected: result.is_ok(),
            next_connection: false,
            reconnect_error: result.err().map(|error| error.user_text()),
        })
    }

    /// Connects to a device without requiring encryption, and keeps that choice
    /// once connected. The user's deliberate answer to
    /// [`ClientError::EncryptionNotEnabled`]. `takeover` ends another PC's
    /// connection, as in [`connect`](Self::connect).
    pub async fn connect_without_encryption(
        &self,
        device: DeviceId,
        takeover: bool,
    ) -> Result<(), ClientError> {
        let op = self.inner.op_lock.lock().await;

        lock(&self.inner.session).suppressed.remove(&device);

        let attempt = Attempt {
            key: None,
            encrypt_data: Some(false),
        };

        self.inner
            .establish(&op, device, attempt, false, takeover)
            .await
    }

    /// The policy now in effect on the device.
    async fn read_policy(&self) -> Result<u8, ClientError> {
        let reply = self
            .configure_device(Configure {
                op: ConfigOp::Get,
                entries: vec![policy_entry(0)],
            })
            .await?;

        match reply.entries.first() {
            Some(ConfigEntry::Numeric { value, .. }) => u8::try_from(*value).map_err(|_| {
                ClientError::Protocol(format!("DATA_ENCRYPTION out of range: {value}"))
            }),
            _ => Err(ClientError::Protocol(
                "GET DATA_ENCRYPTION returned no value".to_owned(),
            )),
        }
    }

    /// Saves the policy in effect.
    async fn save_policy(&self) -> Result<(), ClientError> {
        self.configure_device(Configure {
            op: ConfigOp::Save,
            entries: vec![policy_entry(0)],
        })
        .await
        .map(|_| ())
    }

    /// Sets the policy, with the confirmation the device wants for lowering it.
    async fn write_policy(&self, policy: u8, confirm: bool) -> Result<(), ClientError> {
        let mut entries = vec![policy_entry(i32::from(policy))];

        if confirm {
            entries.push(ConfigEntry::numeric(
                device_param::CONFIRM,
                TARGET_GLOBAL,
                CONFIRM_VALUE as i32,
            ));
        }

        self.configure_device(Configure {
            op: ConfigOp::Set,
            entries,
        })
        .await
        .map(|_| ())
    }
}

/// An entry of `DATA_ENCRYPTION`.
fn policy_entry(value: i32) -> ConfigEntry {
    ConfigEntry::numeric(device_param::DATA_ENCRYPTION, TARGET_GLOBAL, value)
}
