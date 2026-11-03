//! The whole firmware update as one call: transfer, restart, reconnect and the
//! self-test's outcome. A caller only shows the phases as they pass.

use std::sync::Arc;
use std::time::{Duration, Instant};

use protocol::{DeviceId, UpdateState, UpdateStatus};
use serde::Serialize;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::{interval, sleep};

use crate::error::ClientError;
use crate::firmware;
use crate::session::Client;

/// How often the device is asked how far it is.
const POLL: Duration = Duration::from_millis(500);

/// How long the device may take to verify an image it received in full.
const VERIFY_LIMIT: Duration = Duration::from_secs(30);

/// How long a transfer may go without a sign of progress. The device gives up
/// after 10 s without data itself, but it may be erasing its slot before that,
/// and a device that lost power says nothing at all.
const STALL_LIMIT: Duration = Duration::from_secs(20);

/// How long a cancelled transfer may take to end on the device.
const CANCEL_LIMIT: Duration = Duration::from_secs(3);

/// From the restart to the outcome: the 60 s self-test, plus the old image's
/// baseline and the two boots.
const OUTCOME_LIMIT: Duration = Duration::from_secs(120);

/// How long the device gets to act on a `REBOOT` before it is sent again.
const REBOOT_RESEND: Duration = Duration::from_secs(5);

/// Where an update stands. The ones from `Confirmed` on are final.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UpdatePhase {
    /// The device is asked to take the image.
    Sending,

    /// The device is receiving the image.
    Receiving {
        /// Bytes received so far.
        received: u32,
        /// Size of the image.
        total: u32,
    },

    /// The device is checking the image.
    Verifying,

    /// The device was told to restart into the image; waiting for it to answer.
    Restarting,

    /// The new image is testing itself.
    SelfTest,

    /// The new image passed and stays.
    Confirmed {
        /// C5 identity before the update.
        before: String,
        /// C5 identity now.
        after: String,
    },

    /// The new image failed its self-test and the previous one runs again.
    RolledBack {
        /// `UPDATE_STATUS` `error`.
        error: u8,
        /// `UPDATE_STATUS` `detail`: the camera or stream that regressed.
        detail: u8,
    },

    /// The update ended before the device had a verified image.
    Failed {
        /// `UPDATE_STATUS` `error`, when the device reported the failure.
        error: Option<u8>,
        /// The `NACK` reason, when the device refused to begin.
        reason: Option<String>,
        /// What went wrong, for a failure the frontend has no text of its own for.
        text: String,
    },

    /// The transfer was cancelled.
    Cancelled,

    /// The device holds a verified image and boots it at its next restart, but
    /// this update did not restart it, so nothing would follow that boot.
    Held,

    /// The device did not report an outcome in time. It may still decide.
    NoOutcome,
}

/// A failure that came from this side or from a refusal.
fn failure(error: &ClientError) -> UpdatePhase {
    UpdatePhase::Failed {
        error: None,
        reason: error.reason().map(|reason| reason.name().to_owned()),
        text: error.user_text(),
    }
}

/// A failure the device reported.
fn device_failure(status: &UpdateStatus) -> UpdatePhase {
    UpdatePhase::Failed {
        error: Some(status.error as u8),
        reason: None,
        text: status.error.name().to_owned(),
    }
}

/// What an `UPDATE_STATUS` after the restart request says.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Nothing about this image yet.
    Wait,

    /// The device never restarted. This state exists only before the restart,
    /// so a `REBOOT` cannot hit a self-test.
    RestartAgain,

    /// This image runs its self-test.
    SelfTest,

    /// This image passed.
    Confirmed,

    /// This image failed.
    RolledBack { error: u8, detail: u8 },
}

/// Reads a status against the image being installed. Before it restarts the
/// device reports no target, and a record of another image says nothing.
fn verdict(status: &UpdateStatus, identity: &str) -> Verdict {
    if status.state == UpdateState::Ready {
        return Verdict::RestartAgain;
    }

    if status.target != identity {
        return Verdict::Wait;
    }

    match status.state {
        UpdateState::SelfTest => Verdict::SelfTest,
        UpdateState::Confirmed => Verdict::Confirmed,
        UpdateState::RolledBack => Verdict::RolledBack {
            error: status.error as u8,
            detail: status.detail,
        },
        _ => Verdict::Wait,
    }
}

/// Notices a transfer that stopped moving. The upload itself cannot be asked: its
/// bytes wait in the socket's buffer, and TCP takes long to give up on a peer.
struct StallWatch {
    received: u32,
    since: Instant,
}

impl StallWatch {
    fn new(now: Instant) -> Self {
        Self {
            received: 0,
            since: now,
        }
    }

    /// The device reports `received` bytes. Only more of them is progress.
    fn receiving(&mut self, received: u32, now: Instant) {
        if received != self.received {
            self.received = received;
            self.since = now;
        }
    }

    /// The device answered and works on something other than receiving.
    fn working(&mut self, now: Instant) {
        self.since = now;
    }

    fn stalled(&self, now: Instant) -> bool {
        now.duration_since(self.since) > STALL_LIMIT
    }
}

/// The upload runs on, also while a status request waits for its answer. This
/// ends it, and with it the TCP connection, on every way out.
struct Upload(JoinHandle<Result<(), ClientError>>);

impl Drop for Upload {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Keeps automatic connection away while an update runs, on every way out: it
/// could take a restarting device's place with another device.
struct AutoConnectHold<'a>(&'a Client);

impl Drop for AutoConnectHold<'_> {
    fn drop(&mut self) {
        self.0.hold_auto_connect(false);
    }
}

/// Whether a cancel is waiting, which it then uses up.
async fn cancel_waiting(cancel: &Notify) -> bool {
    tokio::select! {
        biased;
        () = cancel.notified() => true,
        () = std::future::ready(()) => false,
    }
}

impl Client {
    /// Installs `image`, whose identity is `identity`
    /// ([`firmware_identity`](crate::firmware_identity)): sends it, restarts the
    /// device once it is verified, connects again whatever the device's
    /// automatic connection setting, and waits for the self-test's verdict. It
    /// never restarts the device during the self-test, which would roll back.
    ///
    /// `report` gets each new phase, and the final one is returned too.
    /// `cancel` ends the transfer. It has no effect from the restart on.
    pub async fn install_firmware(
        &self,
        image: Arc<[u8]>,
        identity: &str,
        cancel: Arc<Notify>,
        mut report: impl FnMut(UpdatePhase),
    ) -> UpdatePhase {
        let mut last = None;
        let mut show = |phase: UpdatePhase| {
            if last.as_ref() != Some(&phase) {
                report(phase.clone());
                last = Some(phase);
            }
        };

        show(UpdatePhase::Sending);

        self.hold_auto_connect(true);
        let _hold = AutoConnectHold(self);

        let outcome = self.run_update(image, identity, cancel, &mut show).await;
        show(outcome.clone());

        outcome
    }

    async fn run_update(
        &self,
        image: Arc<[u8]>,
        identity: &str,
        cancel: Arc<Notify>,
        show: &mut impl FnMut(UpdatePhase),
    ) -> UpdatePhase {
        let Some(device) = self.active_device() else {
            return failure(&ClientError::NotConnected);
        };

        let before = match self.device_info().await {
            Ok(info) => info.c5_identity,
            Err(error) => return failure(&error),
        };

        if let Err(phase) = self.transfer(device, image, identity, cancel, show).await {
            return phase;
        }

        // Only a refusal says the device will not restart. Any other failure
        // leaves that open, and the outcome below tells.
        if let Err(ClientError::Nack { .. }) = self.reboot().await {
            return UpdatePhase::Held;
        }

        show(UpdatePhase::Restarting);

        self.await_outcome(device, identity, before, show).await
    }

    /// Sends the image and follows the device until it holds a verified copy.
    async fn transfer(
        &self,
        device: DeviceId,
        image: Arc<[u8]>,
        identity: &str,
        cancel: Arc<Notify>,
        show: &mut impl FnMut(UpdatePhase),
    ) -> Result<(), UpdatePhase> {
        let (addr, ticket) = self
            .begin_firmware(&image, identity)
            .await
            .map_err(|error| failure(&error))?;

        let mut upload = Upload(tokio::spawn(async move {
            firmware::send_image(addr, &ticket, &image).await
        }));
        let mut uploaded = false;
        let mut verify_until = None;
        let mut stall = StallWatch::new(Instant::now());
        let mut ticker = interval(POLL);

        loop {
            tokio::select! {
                biased;

                () = cancel.notified() => {
                    drop(upload);

                    return Err(self.cancel_transfer().await);
                }

                result = &mut upload.0, if !uploaded => {
                    uploaded = true;
                    verify_until = Some(Instant::now() + VERIFY_LIMIT);

                    let text = match result {
                        Ok(Ok(())) => continue,
                        Ok(Err(error)) => error.to_string(),
                        Err(error) => error.to_string(),
                    };

                    // The device knows better why a transfer ended, if it can tell.
                    return Err(match self.update_status().await {
                        Ok(status) if status.state == UpdateState::Failed => device_failure(&status),
                        _ => UpdatePhase::Failed { error: None, reason: None, text },
                    });
                }

                _ = ticker.tick() => {
                    if verify_until.is_some_and(|until| Instant::now() > until) {
                        return Err(UpdatePhase::NoOutcome);
                    }

                    if !uploaded && stall.stalled(Instant::now()) {
                        return Err(UpdatePhase::Failed {
                            error: None,
                            reason: None,
                            text: "the device stopped taking the image".to_owned(),
                        });
                    }

                    let status = match self.update_status().await {
                        Ok(status) => status,
                        Err(_) => {
                            // A lost connection does not stop the upload. The
                            // limit above ends this if it stays lost.
                            let _ = self.reconnect_for_update(device).await;

                            continue;
                        }
                    };

                    match status.state {
                        UpdateState::WaitingForTcp | UpdateState::Receiving => {
                            stall.receiving(status.received, Instant::now());
                            show(UpdatePhase::Receiving {
                                received: status.received,
                                total: status.image_bytes,
                            });
                        }
                        UpdateState::Verifying => {
                            stall.working(Instant::now());
                            show(UpdatePhase::Verifying);
                        }
                        UpdateState::Ready if cancel_waiting(&cancel).await => return Err(UpdatePhase::Held),
                        UpdateState::Ready => return Ok(()),
                        UpdateState::Failed => return Err(device_failure(&status)),

                        // `UPDATE_BEGIN` left it waiting, so anything else is
                        // what a device that restarted reports without a transfer.
                        _ => {
                            return Err(UpdatePhase::Failed {
                                error: None,
                                reason: None,
                                text: "the device restarted during the transfer".to_owned(),
                            });
                        }
                    }
                }
            }
        }
    }

    /// Cancels on the device, which ends a transfer at its next read and cannot
    /// take back a verified image. Claims only what the device reports.
    async fn cancel_transfer(&self) -> UpdatePhase {
        if self.cancel_update().await.is_err() {
            return UpdatePhase::NoOutcome;
        }

        let deadline = Instant::now() + CANCEL_LIMIT;

        while Instant::now() < deadline {
            match self.update_status().await.map(|status| status.state) {
                Ok(UpdateState::Failed | UpdateState::Idle) => return UpdatePhase::Cancelled,
                Ok(UpdateState::Ready) => return UpdatePhase::Held,
                _ => sleep(POLL).await,
            }
        }

        UpdatePhase::NoOutcome
    }

    /// Stays connected through the restarts until the device reports on this
    /// image.
    async fn await_outcome(
        &self,
        device: DeviceId,
        identity: &str,
        before: String,
        show: &mut impl FnMut(UpdatePhase),
    ) -> UpdatePhase {
        let deadline = Instant::now() + OUTCOME_LIMIT;
        let mut rebooted = Instant::now();

        while Instant::now() < deadline {
            sleep(POLL).await;

            // Does nothing while connected. It fails while the device is away.
            if self.reconnect_for_update(device).await.is_err() {
                continue;
            }

            let Ok(status) = self.update_status().await else {
                continue;
            };

            // The user may have connected to another device in between.
            if self.active_device() != Some(device) {
                continue;
            }

            match verdict(&status, identity) {
                Verdict::Wait => {}
                Verdict::RestartAgain => {
                    if rebooted.elapsed() >= REBOOT_RESEND {
                        rebooted = Instant::now();

                        let _ = self.reboot().await;
                    }
                }
                Verdict::SelfTest => show(UpdatePhase::SelfTest),
                Verdict::Confirmed => {
                    let after = self.device_info().await;

                    return UpdatePhase::Confirmed {
                        before,
                        after: after.map_or_else(|_| identity.to_owned(), |info| info.c5_identity),
                    };
                }
                Verdict::RolledBack { error, detail } => {
                    return UpdatePhase::RolledBack { error, detail };
                }
            }
        }

        UpdatePhase::NoOutcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::UpdateError;

    fn status(state: UpdateState, error: UpdateError, target: &str) -> UpdateStatus {
        UpdateStatus {
            state,
            received: 0,
            image_bytes: 0,
            error,
            detail: 0xFF,
            target: target.to_owned(),
        }
    }

    #[test]
    fn a_device_failure_carries_its_code() {
        // Property: the frontend maps the number to its own text.
        let failed = status(UpdateState::Failed, UpdateError::Sha256Mismatch, "");

        assert!(matches!(
            device_failure(&failed),
            UpdatePhase::Failed {
                error: Some(4),
                reason: None,
                ..
            }
        ));
    }

    #[test]
    fn a_transfer_without_progress_counts_as_stalled() {
        // Property: only more bytes or other work reset the clock, so a device
        // that repeats itself or says nothing runs into the limit.
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let mut stall = StallWatch::new(start);

        assert!(!stall.stalled(later(20)));
        assert!(stall.stalled(later(21)));

        stall.receiving(100, later(15));
        assert!(!stall.stalled(later(35)));

        stall.receiving(100, later(30));
        assert!(stall.stalled(later(36)));

        stall.working(later(36));
        assert!(!stall.stalled(later(50)));
    }

    #[test]
    fn a_record_of_another_image_says_nothing() {
        // Property: an old verdict cannot pass as this update's.
        for state in [
            UpdateState::SelfTest,
            UpdateState::Confirmed,
            UpdateState::RolledBack,
        ] {
            assert_eq!(
                verdict(&status(state, UpdateError::None, "old"), "new"),
                Verdict::Wait
            );
        }
    }

    #[test]
    fn this_images_record_decides() {
        // Property: each state of the record gives its verdict.
        let of = |state, error| verdict(&status(state, error, "new"), "new");

        assert_eq!(
            of(UpdateState::SelfTest, UpdateError::None),
            Verdict::SelfTest
        );
        assert_eq!(
            of(UpdateState::Confirmed, UpdateError::None),
            Verdict::Confirmed
        );
        assert_eq!(
            of(UpdateState::RolledBack, UpdateError::CameraRegression),
            Verdict::RolledBack {
                error: 11,
                detail: 0xFF
            }
        );
    }

    #[test]
    fn a_device_still_ready_did_not_restart() {
        // Property: the C5 reports no target before the restart, and this must
        // still be seen, since nothing else would restart it.
        assert_eq!(
            verdict(&status(UpdateState::Ready, UpdateError::None, ""), "new"),
            Verdict::RestartAgain
        );
    }
}
