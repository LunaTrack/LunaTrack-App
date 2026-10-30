//! Firmware update of the simulated C5: the TCP image upload, the record of
//! the last update and the self-test after the restart.
//!
//! Decisions that the specification leaves open:
//!
//! - The upload runs on its own thread, so the control loop never blocks. The
//!   thread and the control thread share only the [`Record`]; a transfer
//!   writes it only while its id is still current, so a cancelled or replaced
//!   transfer cannot overwrite a newer record.
//! - The simulator never looks inside the image: any bytes with the announced
//!   length and SHA-256 are "valid". `target` is the version string of
//!   `UPDATE_BEGIN`, set when the image is verified.
//! - Extra bytes are detected when they arrive together with the last
//!   announced byte or within 50 ms after it; the sender is expected to stop
//!   at the length.
//! - A restart boots the new image whenever the state is *ready*. The
//!   self-test then lasts [`SimConfig::self_test_ms`](crate::SimConfig) of
//!   simulated time and ends in *confirmed* or, if the configured outcome says
//!   so, in *rolled back* with `CAPTURE_REGRESSION`. A restart during the
//!   self-test rolls the update back.
//! - `EVENT UPDATE_PROGRESS` goes only to the connection that started the
//!   update, on each state change and for each 64 KiB received.

use std::io::{self, Read};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use protocol::{IMAGE_TRIAL, UpdateBegin, UpdateError, UpdateState, UpdateStatus, UpdateTicket};
use sha2::{Digest, Sha256};

use crate::config::{DEFAULT_FIRMWARE, UpdateOutcome, secure_fill};
use crate::shared::lock;

/// Largest image the simulated update partition holds.
pub(crate) const MAX_IMAGE_BYTES: u32 = 1_900_000;

/// Time the PC has to connect, and to send the next bytes.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(10);

/// Granularity of the progress events while receiving.
const PROGRESS_STEP: u32 = 64 * 1024;

/// How long the receiver waits for bytes beyond the announced length.
const OVERSHOOT_WAIT: Duration = Duration::from_millis(50);

/// Length of the token that precedes the image.
const TOKEN_BYTES: usize = 16;

/// Poll interval of the non-blocking accept.
const ACCEPT_POLL: Duration = Duration::from_millis(5);

/// `detail` of a status that names no camera or stream.
const NO_DETAIL: u8 = 0xFF;

/// The record that `UPDATE_STATUS` reports.
#[derive(Debug)]
struct Record {
    /// Identifies the update that owns the record.
    id: u64,

    /// The reported status.
    status: UpdateStatus,
}

/// The record, shared with the transfer thread.
type SharedRecord = Arc<Mutex<Record>>;

/// A status with no transfer and no error.
fn idle_status() -> UpdateStatus {
    UpdateStatus {
        state: UpdateState::Idle,
        received: 0,
        image_bytes: 0,
        error: UpdateError::None,
        detail: NO_DETAIL,
        target: String::new(),
    }
}

/// Whether a transfer is waiting for the PC, receiving or verifying.
fn is_active(state: UpdateState) -> bool {
    matches!(
        state,
        UpdateState::WaitingForTcp | UpdateState::Receiving | UpdateState::Verifying
    )
}

/// Changes the record if `id` still owns it. Returns false when the transfer
/// was cancelled or replaced and must stop.
fn publish(record: &SharedRecord, id: u64, update: impl FnOnce(&mut UpdateStatus)) -> bool {
    let mut guard = lock(record);
    if guard.id != id {
        return false;
    }

    update(&mut guard.status);
    true
}

/// Ends a transfer with `error`.
fn fail(record: &SharedRecord, id: u64, error: UpdateError) {
    publish(record, id, |status| {
        status.state = UpdateState::Failed;
        status.error = error;
    });
}

/// How a read loop ended.
enum Received {
    /// All announced bytes arrived and the token matched.
    Complete,

    /// The transfer ended with this error (already published).
    Failed,
}

/// The accepted connection's work: token, image, digest.
fn receive(
    stream: &mut TcpStream,
    token: &[u8; TOKEN_BYTES],
    request: &UpdateBegin,
    record: &SharedRecord,
    id: u64,
    hasher: &mut Sha256,
) -> Received {
    // A short read timeout lets the loop notice cancellation and silence.
    if stream.set_nonblocking(false).is_err()
        || stream
            .set_read_timeout(Some(Duration::from_millis(100)))
            .is_err()
    {
        fail(record, id, UpdateError::Timeout);
        return Received::Failed;
    }

    let image_bytes = request.image_bytes as usize;
    let total = TOKEN_BYTES + image_bytes;
    let mut buf = vec![0u8; 16 * 1024];
    let mut got = 0usize;
    let mut last_data = Instant::now();

    while got < total {
        // Reading one byte past the end exposes a sender that overshoots.
        let want = (total - got + 1).min(buf.len());

        match stream.read(&mut buf[..want]) {
            // The sender closed before the announced length.
            Ok(0) => {
                fail(record, id, UpdateError::WrongLength);
                return Received::Failed;
            }
            Ok(count) => {
                last_data = Instant::now();

                if got + count > total {
                    fail(record, id, UpdateError::WrongLength);
                    return Received::Failed;
                }

                // The first bytes are the token, the rest is the image.
                let token_part = TOKEN_BYTES.saturating_sub(got).min(count);
                if token_part > 0 && buf[..token_part] != token[got..got + token_part] {
                    fail(record, id, UpdateError::WrongToken);
                    return Received::Failed;
                }
                hasher.update(&buf[token_part..count]);
                got += count;

                let image_got = got.saturating_sub(TOKEN_BYTES);
                if !publish(record, id, |status| {
                    status.received = u32::try_from(image_got).unwrap_or(u32::MAX);
                }) {
                    return Received::Failed;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                // Cancelled or replaced while waiting?
                if lock(record).id != id {
                    return Received::Failed;
                }
                if last_data.elapsed() > TRANSFER_TIMEOUT {
                    fail(record, id, UpdateError::Timeout);
                    return Received::Failed;
                }
            }
            Err(_) => {
                fail(record, id, UpdateError::WrongLength);
                return Received::Failed;
            }
        }
    }

    // A sender that overshoots may still have bytes in flight.
    let overshoot = stream
        .set_read_timeout(Some(OVERSHOOT_WAIT))
        .is_ok_and(|()| matches!(stream.read(&mut buf[..1]), Ok(count) if count > 0));
    if overshoot {
        fail(record, id, UpdateError::WrongLength);
        return Received::Failed;
    }

    Received::Complete
}

/// Transfer thread body: accept, receive, verify.
fn transfer(
    listener: TcpListener,
    token: [u8; TOKEN_BYTES],
    request: UpdateBegin,
    record: SharedRecord,
    id: u64,
) {
    // Wait for the PC's connection.
    let started = Instant::now();
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if lock(&record).id != id {
                    return;
                }
                if started.elapsed() > TRANSFER_TIMEOUT {
                    fail(&record, id, UpdateError::Timeout);
                    return;
                }
                thread::sleep(ACCEPT_POLL);
            }
            Err(_) => {
                fail(&record, id, UpdateError::Timeout);
                return;
            }
        }
    };

    if !publish(&record, id, |status| status.state = UpdateState::Receiving) {
        return;
    }

    let mut hasher = Sha256::new();
    if let Received::Failed = receive(&mut stream, &token, &request, &record, id, &mut hasher) {
        return;
    }

    // The image is complete; the digest decides.
    if !publish(&record, id, |status| status.state = UpdateState::Verifying) {
        return;
    }
    let digest = hasher.finalize();

    if digest.as_slice() == request.sha256 {
        publish(&record, id, |status| {
            status.state = UpdateState::Ready;
            status.target.clone_from(&request.version);
        });
    } else {
        fail(&record, id, UpdateError::Sha256Mismatch);
    }

    // Dropping the stream closes it, which is the PC's completion signal.
}

/// The update state of the simulated C5.
pub(crate) struct UpdateCtl {
    record: SharedRecord,

    /// Identity of the running image, replaced by a confirmed update.
    firmware: String,

    /// When the self-test of the booted update ends.
    self_test_until: Option<Instant>,

    /// What the self-test decides.
    outcome: UpdateOutcome,

    /// Length of the self-test.
    self_test: Duration,

    /// Connection that started the update and gets its progress events.
    notify_conn: Option<u32>,

    /// Summary of the last event sent, to detect the next change.
    last_sent: (UpdateState, u32, UpdateError),

    /// Next id for a record.
    next_id: u64,
}

impl UpdateCtl {
    /// A C5 that never updated.
    pub fn new(outcome: UpdateOutcome, self_test: Duration) -> Self {
        Self {
            record: Arc::new(Mutex::new(Record {
                id: 0,
                status: idle_status(),
            })),
            firmware: DEFAULT_FIRMWARE.to_owned(),
            self_test_until: None,
            outcome,
            self_test,
            notify_conn: None,
            last_sent: (UpdateState::Idle, 0, UpdateError::None),
            next_id: 1,
        }
    }

    /// Identity of the running image.
    pub fn firmware(&self) -> &str {
        &self.firmware
    }

    /// The status `UPDATE_STATUS` reports.
    pub fn status(&self) -> UpdateStatus {
        lock(&self.record).status.clone()
    }

    /// Whether a transfer is waiting, receiving or verifying.
    pub fn transfer_active(&self) -> bool {
        is_active(lock(&self.record).status.state)
    }

    /// Whether the booted update is still in its self-test.
    pub fn self_test_running(&self) -> bool {
        self.self_test_until.is_some()
    }

    /// `DEVICE_INFO` image flags.
    pub fn image_flags(&self) -> u8 {
        if self.self_test_running() {
            IMAGE_TRIAL
        } else {
            0
        }
    }

    /// Replaces the record with `status`, owned by a new id, and returns the id.
    fn replace(&mut self, status: UpdateStatus) -> u64 {
        let id = self.next_id;
        self.next_id += 1;

        let mut record = lock(&self.record);
        record.id = id;
        record.status = status;

        id
    }

    /// Cancels the pending update (`UPDATE_BEGIN` with zero bytes).
    pub fn cancel(&mut self, conn_id: u32) {
        self.replace(UpdateStatus {
            state: UpdateState::Failed,
            error: UpdateError::Cancelled,
            ..idle_status()
        });
        self.watch(conn_id);
    }

    /// Opens the update socket on `ip` and starts the transfer thread.
    pub fn begin(
        &mut self,
        ip: IpAddr,
        request: &UpdateBegin,
        conn_id: u32,
    ) -> io::Result<UpdateTicket> {
        let listener = TcpListener::bind((ip, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();

        let mut token = [0u8; TOKEN_BYTES];
        secure_fill(&mut token);

        let id = self.replace(UpdateStatus {
            state: UpdateState::WaitingForTcp,
            image_bytes: request.image_bytes,
            ..idle_status()
        });
        self.watch(conn_id);

        let (request, record) = (request.clone(), Arc::clone(&self.record));
        thread::Builder::new()
            .name("sim-update".into())
            .spawn(move || transfer(listener, token, request, record, id))?;

        Ok(UpdateTicket { port, token })
    }

    /// Makes `conn_id` the receiver of progress events.
    fn watch(&mut self, conn_id: u32) {
        self.notify_conn = Some(conn_id);

        let status = self.status();
        self.last_sent = Self::summary(&status);
    }

    /// What distinguishes one progress event from the next.
    fn summary(status: &UpdateStatus) -> (UpdateState, u32, UpdateError) {
        (status.state, status.received / PROGRESS_STEP, status.error)
    }

    /// The status to announce to `conn_id` if it changed since the last call.
    pub fn take_progress(&mut self, conn_id: u32) -> Option<UpdateStatus> {
        if self.notify_conn != Some(conn_id) {
            return None;
        }

        let status = self.status();
        let summary = Self::summary(&status);
        if summary == self.last_sent {
            return None;
        }

        self.last_sent = summary;
        Some(status)
    }

    /// The C5 restarts: a ready image boots into its self-test, a running
    /// self-test is rolled back, a transfer in flight is lost.
    pub fn on_restart(&mut self, now: Instant) {
        self.notify_conn = None;
        let mut status = self.status();

        match status.state {
            UpdateState::Ready => {
                status.state = UpdateState::SelfTest;
                status.error = UpdateError::None;
                status.detail = NO_DETAIL;
                self.self_test_until = Some(now + self.self_test);
            }
            UpdateState::SelfTest => {
                status.state = UpdateState::RolledBack;
                status.error = UpdateError::ResetDuringSelfTest;
                self.self_test_until = None;
            }
            state if is_active(state) => status = idle_status(),
            _ => return,
        }

        self.replace(status);
    }

    /// Ends the self-test when its time is up.
    pub fn tick(&mut self, now: Instant) {
        if !self.self_test_until.is_some_and(|until| until <= now) {
            return;
        }
        self.self_test_until = None;

        let mut status = self.status();
        match self.outcome {
            UpdateOutcome::Confirm => {
                status.state = UpdateState::Confirmed;
                status.error = UpdateError::None;
                self.firmware.clone_from(&status.target);
            }
            UpdateOutcome::Rollback => {
                status.state = UpdateState::RolledBack;
                status.error = UpdateError::CaptureRegression;
                // Stream 0 is the one that "regressed".
                status.detail = 0;
            }
        }

        self.replace(status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Property: a ready image enters the self-test on restart and is
    // confirmed with the new identity when the time is up; a second restart
    // during the self-test would roll back.
    #[test]
    fn self_test_confirms_the_new_identity() {
        let mut ctl = UpdateCtl::new(UpdateOutcome::Confirm, Duration::from_millis(10));
        ctl.replace(UpdateStatus {
            state: UpdateState::Ready,
            target: "new".to_owned(),
            ..idle_status()
        });

        let start = Instant::now();
        ctl.on_restart(start);
        assert_eq!(ctl.status().state, UpdateState::SelfTest);
        assert_eq!(ctl.image_flags(), IMAGE_TRIAL);

        ctl.tick(start + Duration::from_millis(11));
        assert_eq!(ctl.status().state, UpdateState::Confirmed);
        assert_eq!(ctl.firmware(), "new");
        assert_eq!(ctl.image_flags(), 0);
    }

    // Property: a restart during the self-test rolls back and keeps the old
    // identity.
    #[test]
    fn restart_during_self_test_rolls_back() {
        let mut ctl = UpdateCtl::new(UpdateOutcome::Confirm, Duration::from_secs(5));
        ctl.replace(UpdateStatus {
            state: UpdateState::Ready,
            target: "new".to_owned(),
            ..idle_status()
        });

        ctl.on_restart(Instant::now());
        ctl.on_restart(Instant::now());

        let status = ctl.status();
        assert_eq!(status.state, UpdateState::RolledBack);
        assert_eq!(status.error, UpdateError::ResetDuringSelfTest);
        assert_eq!(ctl.firmware(), DEFAULT_FIRMWARE);
    }
}
