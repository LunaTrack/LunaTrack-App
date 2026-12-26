//! The data plane: one UDP socket, the reorder front and three decode workers.
//!
//! ```text
//!   data socket --> receiver thread --(SequencerEvent by stream)--> worker 0/1/2
//!                    ReceiveFront                                   StreamPipeline
//!                    (poll every ~5 ms)  <--(restart reason)------- (check on ticks)
//!                                                                      |
//!                                              frame slot per stream <-+
//!                                                      |
//!                                              forwarder thread --> bounded channel --> UI
//! ```
//!
//! - The **receiver thread** owns the socket and the
//!   [`ReceiveFront`](codec::ReceiveFront). It polls a non-blocking socket
//!   instead of using a receive timeout: on Windows a datagram arriving as
//!   `SO_RCVTIMEO` expires can be lost. It accepts datagrams only from the
//!   connected C5's IP address. On an encrypted connection it decrypts each
//!   datagram in place before parsing it (the key arrives with the peer).
//! - Each **worker** owns a [`StreamPipeline`](codec::StreamPipeline) (decode is
//!   the CPU work) and reports a restart reason back to the receiver thread.
//! - The **forwarder** keeps the newest frame per stream and passes it on at
//!   most `frame_rate_limit_hz` times per second, so a slow UI never blocks
//!   decoding and always gets the latest picture.
//!
//! The receiver never talks control: a restart request becomes a [`Notice`]
//! for the session layer, and the receiver drops records until the next
//! `start_epoch`.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use codec::{
    DiscardReason, LossPolicy, PipelineEvent, ReceiveFront, RestartReason, StreamPipeline,
    StreamStats, event_stream,
};
use protocol::{
    DataError, DataKey, DataRecord, PushOutcome, SequencerConfig, SequencerEvent, SequencerStats,
    decrypt_record,
};

use crate::config::ClientConfig;
use crate::error::ClientError;
use crate::events::{FrameTap, FrameUpdate};
use crate::util::{LogThrottle, MAX_DATAGRAM_BYTES, lock};

/// Number of camera streams.
const STREAMS: usize = 3;

/// Receive buffer requested for the data socket.
const RECV_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// Period of the front's `poll` and of the workers' loss checks.
const TICK: Duration = Duration::from_millis(5);

/// Sleep when the socket is empty.
const IDLE_SLEEP: Duration = Duration::from_millis(1);

/// Datagrams handled per loop pass before commands and ticks get a turn.
const MAX_BURST: usize = 512;

/// Frames waiting in the channel to the UI.
const FRAME_QUEUE_DEPTH: usize = 4;

/// Most records of a not yet announced epoch that are kept.
const EARLY_MAX_RECORDS: usize = 256;

/// How long such a record stays useful.
const EARLY_MAX_AGE: Duration = Duration::from_secs(1);

/// At most one DEBUG line per kind and interval for events that can arrive in
/// floods (rejected datagrams, losses, discards).
const LOG_INTERVAL: Duration = Duration::from_secs(1);

/// How long `reset_stats` waits for the threads before giving up.
const RESET_WAIT: Duration = Duration::from_secs(1);

/// Throttle kinds for sequencer gaps, one per stream.
const LOST_KINDS: [&str; STREAMS] = ["lost-0", "lost-1", "lost-2"];

/// Throttle kinds for decoder discards, one per stream.
const DISCARD_KINDS: [&str; STREAMS] = ["discard-0", "discard-1", "discard-2"];

/// Something the session layer must act on.
#[derive(Debug)]
pub(crate) enum Notice {
    /// Sustained loss: the receiver stopped itself and wants a new epoch.
    RestartRequested {
        /// Epoch that was being decoded.
        epoch: u16,
        /// What the loss monitor saw.
        reason: RestartReason,
    },
}

/// Counters of all streams at one instant.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReceiverSnapshot {
    /// Decoder and sequencer counters per stream.
    pub streams: [StreamStats; STREAMS],

    /// Frames handed to the UI channel per stream.
    pub forwarded: [u64; STREAMS],

    /// Frames replaced before the UI took them, per stream.
    pub superseded: [u64; STREAMS],

    /// Datagrams that were not valid records.
    pub bad_datagrams: u64,

    /// Datagrams from an address other than the C5's.
    pub foreign_datagrams: u64,
}

/// Instructions for the receiver thread.
enum Command {
    /// The C5 to accept records from, and the key of an encrypted connection.
    SetPeer {
        peer: Option<IpAddr>,
        key: Option<DataKey>,
    },
    StartEpoch(u16),
    Stop,

    /// The cameras left out of capture, which the loss monitors ignore.
    SetExcluded([bool; STREAMS]),

    /// Zero every counter; answered on the channel once nothing is left over.
    ResetStats(Sender<()>),
    Shutdown,
}

/// Instructions for a worker.
enum WorkerMsg {
    Start {
        epoch: u16,
        generation: u64,
        now_ms: u64,
    },
    Stop,

    /// The camera is left out of capture (or back in): its silence is no fault.
    Exclude {
        excluded: bool,
        now_ms: u64,
    },

    /// Forget the pipeline's counters and state; answered when done.
    Reset(Sender<()>),
    Event(SequencerEvent, u64),
    Tick(u64),
    Shutdown,
}

/// A worker's request to restart, tagged with the epoch run it belongs to.
struct Report {
    generation: u64,
    reason: RestartReason,
}

/// Counters shared by all threads.
#[derive(Default)]
struct Shared {
    streams: [Mutex<StreamStats>; STREAMS],
    sequencer: Mutex<[SequencerStats; STREAMS]>,
    forwarded: [AtomicU64; STREAMS],
    superseded: [AtomicU64; STREAMS],
    bad_datagrams: AtomicU64,
    foreign_datagrams: AtomicU64,

    /// Set once by the owner, before frames flow in practice; read by the decode threads.
    tap: OnceLock<FrameTap>,
}

/// The newest undelivered frame of each stream.
struct FrameSlots {
    state: Mutex<SlotState>,
    wake: Condvar,
}

/// Contents of [`FrameSlots`].
struct SlotState {
    frames: [Option<FrameUpdate>; STREAMS],
    closed: bool,
}

impl FrameSlots {
    /// Stores `frame`, replacing an undelivered older one of the same stream.
    fn offer(&self, frame: FrameUpdate, shared: &Shared) {
        let stream = usize::from(frame.stream);
        let replaced = lock(&self.state).frames[stream].replace(frame).is_some();

        if replaced {
            shared.superseded[stream].fetch_add(1, Ordering::Relaxed);
        }
        self.wake.notify_one();
    }

    /// Wakes the forwarder for the last time.
    fn close(&self) {
        lock(&self.state).closed = true;
        self.wake.notify_all();
    }
}

/// Handle to the data plane.
pub(crate) struct DataReceiver {
    commands: Sender<Command>,
    local_port: u16,
    shared: Arc<Shared>,
    slots: Arc<FrameSlots>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl DataReceiver {
    /// Sets the tap that the decode threads call for every frame. Only the
    /// first call counts.
    pub(crate) fn set_tap(&self, tap: FrameTap) {
        let _ = self.shared.tap.set(tap);
    }

    /// Binds the data socket and starts the receiver, worker and forwarder
    /// threads. Restart requests arrive on `notices`.
    pub(crate) fn spawn(
        config: &ClientConfig,
        notices: tokio::sync::mpsc::UnboundedSender<Notice>,
    ) -> Result<(Self, mpsc::Receiver<FrameUpdate>), ClientError> {
        let socket = bind_socket(config)?;
        let local_port = socket
            .local_addr()
            .map_err(|e| ClientError::Io(format!("data socket: {e}")))?
            .port();

        let origin = Instant::now();
        let shared = Arc::new(Shared::default());
        let slots = Arc::new(FrameSlots {
            state: Mutex::new(SlotState {
                frames: [None, None, None],
                closed: false,
            }),
            wake: Condvar::new(),
        });
        let (frame_tx, frame_rx) = mpsc::sync_channel(FRAME_QUEUE_DEPTH);
        let (report_tx, report_rx) = mpsc::channel();
        let (command_tx, command_rx) = mpsc::channel();

        let mut threads = Vec::new();
        let mut worker_senders = Vec::new();

        // One decode worker per camera.
        for stream in 0..STREAMS {
            let (tx, rx) = mpsc::channel();
            worker_senders.push(tx);

            let worker = Worker {
                stream: stream as u8,
                policy: config.pipeline.loss,
                pipeline: StreamPipeline::new(stream as u8, config.pipeline.loss),
                shared: Arc::clone(&shared),
                slots: Arc::clone(&slots),
                reports: report_tx.clone(),
                run: None,
                throttle: LogThrottle::new(LOG_INTERVAL),
            };
            threads.push(spawn_thread(
                &format!("client-decode-{stream}"),
                move || {
                    worker.run(rx);
                },
            )?);
        }

        // The forwarder paces frames to the UI.
        let min_interval = min_frame_interval(config.frame_rate_limit_hz);
        {
            let (slots, shared) = (Arc::clone(&slots), Arc::clone(&shared));
            threads.push(spawn_thread("client-frames", move || {
                forward_frames(&slots, &frame_tx, &shared, min_interval);
            })?);
        }

        let workers: [Sender<WorkerMsg>; STREAMS] = worker_senders
            .try_into()
            .map_err(|_| ClientError::Protocol("worker count".to_owned()))?;

        // The receiver thread owns the socket and the reorder front.
        let main = ReceiverThread {
            socket,
            sequencer: config.pipeline.sequencer,
            front: ReceiveFront::new(config.pipeline.sequencer),
            throttle: LogThrottle::new(LOG_INTERVAL),
            workers,
            reports: report_rx,
            notices,
            shared: Arc::clone(&shared),
            origin,
            peer: None,
            data_key: None,
            epoch: None,
            generation: 0,
            events: Vec::new(),
            early: VecDeque::new(),
        };
        threads.push(spawn_thread("client-receiver", move || {
            main.run(&command_rx)
        })?);

        let receiver = Self {
            commands: command_tx,
            local_port,
            shared,
            slots,
            threads: Mutex::new(threads),
        };

        Ok((receiver, frame_rx))
    }

    /// The port the data socket listens on.
    pub(crate) fn local_port(&self) -> u16 {
        self.local_port
    }

    /// Accepts datagrams only from `peer` (none drops everything). With a
    /// `key` every datagram is decrypted before it is parsed and a plaintext
    /// one is rejected; without one, any record with a flag bit set is.
    ///
    /// The key belongs to one connection: every new connection sets its own,
    /// and [`clear_peer`](Self::clear_peer) drops it.
    pub(crate) fn set_peer(&self, peer: Option<IpAddr>, key: Option<DataKey>) {
        let _ = self.commands.send(Command::SetPeer { peer, key });
    }

    /// Forgets the peer and the data key: the connection ended.
    pub(crate) fn clear_peer(&self) {
        self.set_peer(None, None);
    }

    /// `EPOCH_STARTED` seen: decode records of `epoch` from sequence 0.
    pub(crate) fn start_epoch(&self, epoch: u16) {
        let _ = self.commands.send(Command::StartEpoch(epoch));
    }

    /// Drops every record until the next [`start_epoch`](Self::start_epoch).
    pub(crate) fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }

    /// Sets which cameras the device leaves out of capture. The loss monitors
    /// never ask for a restart because of an excluded stream; its records, if
    /// any arrive, are still decoded. Applies to the epoch running now and to
    /// the next ones, until [`reset_stats`](Self::reset_stats).
    pub(crate) fn set_excluded(&self, excluded: [bool; STREAMS]) {
        let _ = self.commands.send(Command::SetExcluded(excluded));
    }

    /// Zeroes every counter and forgets all decoding state, then returns.
    ///
    /// Counters belong to one connection to a device, so the session layer
    /// calls this when a new connection is accepted. The receiver must be
    /// stopped (it is, between connections). When this returns, the next
    /// [`snapshot`](Self::snapshot) is all zero, and frames of the previous
    /// connection that were still waiting for the UI are gone.
    pub(crate) fn reset_stats(&self) {
        let (done_tx, done_rx) = mpsc::channel();

        if self.commands.send(Command::ResetStats(done_tx)).is_ok() {
            // A receiver thread that is gone (shutdown) never answers.
            let _ = done_rx.recv_timeout(RESET_WAIT);
        }

        lock(&self.slots.state).frames = [None, None, None];
    }

    /// Current counters.
    pub(crate) fn snapshot(&self) -> ReceiverSnapshot {
        let sequencer = *lock(&self.shared.sequencer);
        let mut snapshot = ReceiverSnapshot {
            bad_datagrams: self.shared.bad_datagrams.load(Ordering::Relaxed),
            foreign_datagrams: self.shared.foreign_datagrams.load(Ordering::Relaxed),
            ..ReceiverSnapshot::default()
        };

        for stream in 0..STREAMS {
            snapshot.streams[stream] = StreamStats {
                sequencer: sequencer[stream],
                ..*lock(&self.shared.streams[stream])
            };
            snapshot.forwarded[stream] = self.shared.forwarded[stream].load(Ordering::Relaxed);
            snapshot.superseded[stream] = self.shared.superseded[stream].load(Ordering::Relaxed);
        }

        snapshot
    }

    /// Stops and joins every thread. Safe to call more than once.
    pub(crate) fn shutdown(&self) {
        let _ = self.commands.send(Command::Shutdown);
        self.slots.close();

        let threads: Vec<_> = lock(&self.threads).drain(..).collect();
        for handle in threads {
            // A panicked thread has nothing left to clean up.
            let _ = handle.join();
        }
    }
}

impl Drop for DataReceiver {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Starts a named thread.
fn spawn_thread(
    name: &str,
    body: impl FnOnce() + Send + 'static,
) -> Result<JoinHandle<()>, ClientError> {
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
        .map_err(|e| ClientError::Io(format!("cannot start thread {name}: {e}")))
}

/// Creates the non-blocking data socket with a large receive buffer.
fn bind_socket(config: &ClientConfig) -> Result<UdpSocket, ClientError> {
    let io_error = |e: std::io::Error| ClientError::Io(format!("data socket: {e}"));

    let socket = socket2::Socket::new(
        socket2::Domain::for_address(config.data_bind),
        socket2::Type::DGRAM,
        None,
    )
    .map_err(io_error)?;

    // Three cameras burst at once; a small buffer would drop records. The OS
    // may clamp the size, which is not an error.
    if let Err(e) = socket.set_recv_buffer_size(RECV_BUFFER_BYTES) {
        tracing::warn!("cannot enlarge the data receive buffer: {e}");
    }

    socket.bind(&config.data_bind.into()).map_err(io_error)?;
    socket.set_nonblocking(true).map_err(io_error)?;

    Ok(socket.into())
}

/// Shortest allowed gap between two frames of a stream.
fn min_frame_interval(limit_hz: f32) -> Duration {
    if limit_hz.is_finite() && limit_hz > 0.0 {
        Duration::from_secs_f32(1.0 / limit_hz)
    } else {
        Duration::ZERO
    }
}

/// Milliseconds since `origin`, the clock of the pipeline.
fn now_ms(origin: Instant) -> u64 {
    origin.elapsed().as_millis() as u64
}

/// A valid record that arrived before its epoch was announced.
struct EarlyRecord {
    at: Instant,
    epoch: u16,
    datagram: Vec<u8>,
}

/// State of the receiver thread.
struct ReceiverThread {
    socket: UdpSocket,

    /// Kept to rebuild the front when the counters are reset.
    sequencer: SequencerConfig,
    front: ReceiveFront,

    /// Keeps floods of DEBUG lines (rejects, losses) to one per second and kind.
    throttle: LogThrottle,
    workers: [Sender<WorkerMsg>; STREAMS],
    reports: mpsc::Receiver<Report>,
    notices: tokio::sync::mpsc::UnboundedSender<Notice>,
    shared: Arc<Shared>,
    origin: Instant,

    /// Only this IP address may send records.
    peer: Option<IpAddr>,

    /// Key of the current connection's encrypted records; `None` on a
    /// plaintext connection.
    data_key: Option<DataKey>,

    /// Epoch being decoded; `None` while stopped.
    epoch: Option<u16>,

    /// Identifies the current epoch run, so late reports are ignored.
    generation: u64,

    /// Reused buffer for released sequencer events.
    events: Vec<SequencerEvent>,

    /// Records of an epoch that `EPOCH_STARTED` has not announced yet.
    ///
    /// The C5 starts sending right after it answers, so the first records can
    /// overtake the control reply on this side. They are kept briefly and fed
    /// in when their epoch starts, so the stream still begins at sequence 0.
    early: VecDeque<EarlyRecord>,
}

impl ReceiverThread {
    /// The thread body.
    fn run(mut self, commands: &mpsc::Receiver<Command>) {
        let mut buf = vec![0u8; MAX_DATAGRAM_BYTES];
        let mut last_tick = Instant::now();

        loop {
            // Commands first, so a stop takes effect before more records.
            while let Ok(command) = commands.try_recv() {
                match command {
                    Command::SetPeer { peer, key } => {
                        self.peer = peer;
                        self.data_key = key;
                    }
                    Command::StartEpoch(epoch) => self.start_epoch(epoch),
                    Command::Stop => self.stop(),
                    Command::SetExcluded(excluded) => self.set_excluded(excluded),
                    Command::ResetStats(done) => self.reset_stats(&done),
                    Command::Shutdown => {
                        self.shut_workers();
                        return;
                    }
                }
            }

            let received = self.drain_socket(&mut buf);

            // The front's timeout-driven loss detection and the workers' loss checks.
            if last_tick.elapsed() >= TICK {
                last_tick = Instant::now();
                self.tick();
            }

            self.handle_reports();

            if received == 0 {
                thread::sleep(IDLE_SLEEP);
            }
        }
    }

    /// Reads everything queued on the socket (up to a burst) and returns how
    /// many datagrams arrived.
    fn drain_socket(&mut self, buf: &mut [u8]) -> usize {
        let mut received = 0;

        while received < MAX_BURST {
            match self.socket.recv_from(buf) {
                Ok((len, src)) => {
                    received += 1;
                    self.handle_datagram(&mut buf[..len], src);
                }

                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,

                // An ICMP "port unreachable" surfaces as a receive error on
                // Windows; the socket is fine.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}

                Err(e) => {
                    tracing::warn!("data receive failed: {e}");
                    break;
                }
            }
        }

        received
    }

    /// Gates, decrypts and feeds one datagram to the front.
    ///
    /// On an encrypted connection the datagram is decrypted in place before
    /// anything else reads it, so the front, the logs and the records kept for
    /// an epoch that has not started yet all see plaintext.
    fn handle_datagram(&mut self, datagram: &mut [u8], src: SocketAddr) {
        let len = datagram.len();

        // Camera data is unauthenticated apart from its encryption; the source
        // address is the first gate, so records from anyone but the C5 are
        // dropped.
        if self.peer != Some(src.ip().to_canonical()) {
            self.shared
                .foreign_datagrams
                .fetch_add(1, Ordering::Relaxed);

            if let Some(suppressed) = self.throttle.allow("foreign") {
                tracing::debug!(
                    %src,
                    expected = ?self.peer,
                    suppressed,
                    "data datagram from a foreign source dropped"
                );
            }

            return;
        }

        // An encrypted connection accepts only encrypted records; a wrong key
        // shows up as a CRC failure in the front below.
        let opened = self
            .data_key
            .as_ref()
            .map_or(Ok(()), |key| decrypt_record(datagram, key));
        if let Err(error) = opened {
            self.shared.bad_datagrams.fetch_add(1, Ordering::Relaxed);
            self.log_rejected(&error, src, len);

            return;
        }

        let now = now_ms(self.origin);
        match self.front.push_datagram(datagram, now, &mut self.events) {
            Ok(outcome) => {
                if outcome == PushOutcome::OtherEpoch {
                    self.keep_early(datagram);
                }
                self.log_outcome(datagram, outcome);
            }
            Err(error) => {
                self.shared.bad_datagrams.fetch_add(1, Ordering::Relaxed);
                self.log_rejected(&error, src, len);
            }
        }
        self.route(now);
    }

    /// Logs what the sequencer did with a valid record.
    ///
    /// TRACE has every record. DEBUG has the ones that are not plain
    /// progress, at most one line per second and kind.
    fn log_outcome(&mut self, datagram: &[u8], outcome: PushOutcome) {
        let kind = match outcome {
            PushOutcome::Accepted => None,
            PushOutcome::OtherEpoch => Some("other-epoch"),
            PushOutcome::Duplicate => Some("duplicate"),
            PushOutcome::Stale => Some("stale"),
        };

        // The record is parsed a second time here (the front does not hand it
        // back), so skip the work when nobody listens.
        let wanted = tracing::enabled!(tracing::Level::TRACE)
            || (kind.is_some() && tracing::enabled!(tracing::Level::DEBUG));
        if !wanted {
            return;
        }
        let Ok(record) = DataRecord::parse(datagram) else {
            return;
        };

        tracing::trace!(
            stream = record.stream_id,
            epoch = record.epoch,
            seq = record.sequence,
            ?outcome,
            "data record"
        );

        let Some(kind) = kind else { return };
        if let Some(suppressed) = self.throttle.allow(kind) {
            tracing::debug!(
                stream = record.stream_id,
                epoch = record.epoch,
                seq = record.sequence,
                accepted_epoch = ?self.epoch,
                suppressed,
                "data record {kind}"
            );
        }
    }

    /// Logs a datagram that is not a valid record, at most once a second per
    /// kind of defect.
    fn log_rejected(&mut self, error: &DataError, src: std::net::SocketAddr, len: usize) {
        let kind = match error {
            DataError::BadLength(_) => "bad-length",
            DataError::BadMagic(_) => "bad-magic",
            DataError::BadVersion(_) => "bad-version",
            DataError::BadStream(_) => "bad-stream",
            DataError::ReservedFlags(_) => "reserved-flags",
            DataError::NotEncrypted => "not-encrypted",
            DataError::BadPayloadLength(_) => "bad-payload-length",
            DataError::BadCrc { .. } => "bad-crc",
        };

        if let Some(suppressed) = self.throttle.allow(kind) {
            tracing::debug!(%src, len, kind, suppressed, "data datagram rejected: {error}");
        }
    }

    /// Remembers a valid record that the front refused for its epoch.
    ///
    /// The record is stored decrypted (it was opened before the front saw it),
    /// so replaying it later needs no key.
    fn keep_early(&mut self, datagram: &[u8]) {
        // The front only reports `OtherEpoch` for a parsed record, so the epoch
        // field (bytes 4 and 5 of the header) is there.
        let Some(epoch) = datagram.get(4..6).map(|b| u16::from_le_bytes([b[0], b[1]])) else {
            return;
        };

        if self.early.len() >= EARLY_MAX_RECORDS {
            self.early.pop_front();
        }
        self.early.push_back(EarlyRecord {
            at: Instant::now(),
            epoch,
            datagram: datagram.to_vec(),
        });
    }

    /// Feeds the kept records of the epoch that just started, oldest first.
    fn replay_early(&mut self, epoch: u16, now: u64) {
        while let Some(record) = self.early.pop_front() {
            if record.epoch == epoch && record.at.elapsed() < EARLY_MAX_AGE {
                // Already parsed once; a failure here cannot happen and would
                // only drop the record.
                let _ = self
                    .front
                    .push_datagram(&record.datagram, now, &mut self.events);
            }
        }

        self.route(now);
    }

    /// Sends released events to the worker of their stream.
    fn route(&mut self, now: u64) {
        for event in self.events.drain(..) {
            let stream = usize::from(event_stream(&event));

            // A gap the sequencer gave up on; the decoder will discard a frame.
            if let SequencerEvent::Lost { first, count, .. } = &event
                && let Some(kind) = LOST_KINDS.get(stream)
                && let Some(suppressed) = self.throttle.allow(kind)
            {
                tracing::debug!(stream, first, count, suppressed, "sequences declared lost");
            }

            if let Some(worker) = self.workers.get(stream) {
                // A worker that is gone means shutdown is under way.
                let _ = worker.send(WorkerMsg::Event(event, now));
            }
        }
    }

    /// Periodic work: release timed-out gaps, tick the workers, publish counters.
    fn tick(&mut self) {
        let now = now_ms(self.origin);

        if self.epoch.is_some() {
            self.front.poll(now, &mut self.events);
            self.route(now);

            for worker in &self.workers {
                let _ = worker.send(WorkerMsg::Tick(now));
            }
        }

        let mut sequencer = lock(&self.shared.sequencer);
        for (stream, stats) in sequencer.iter_mut().enumerate() {
            *stats = self.front.stats(stream as u8);
        }
    }

    /// Epoch start: a fresh run for the front and every worker.
    fn start_epoch(&mut self, epoch: u16) {
        self.generation += 1;
        self.epoch = Some(epoch);
        self.front.start_epoch(epoch);
        tracing::debug!(
            epoch,
            early = self.early.len(),
            "receiver follows the epoch"
        );

        let now = now_ms(self.origin);
        for worker in &self.workers {
            let _ = worker.send(WorkerMsg::Start {
                epoch,
                generation: self.generation,
                now_ms: now,
            });
        }

        self.replay_early(epoch, now);
    }

    /// Stops decoding; records are dropped until the next epoch.
    fn stop(&mut self) {
        self.generation += 1;
        self.epoch = None;
        self.front.stop();

        for worker in &self.workers {
            let _ = worker.send(WorkerMsg::Stop);
        }
    }

    /// Tells each worker whether its camera is left out of capture.
    fn set_excluded(&self, excluded: [bool; STREAMS]) {
        let now_ms = now_ms(self.origin);

        for (worker, excluded) in self.workers.iter().zip(excluded) {
            let _ = worker.send(WorkerMsg::Exclude { excluded, now_ms });
        }
    }

    /// Starts over with zero counters: a new front, new worker pipelines.
    fn reset_stats(&mut self, done: &Sender<()>) {
        self.stop();
        self.front = ReceiveFront::new(self.sequencer);
        self.early.clear();

        for counter in [&self.shared.bad_datagrams, &self.shared.foreign_datagrams] {
            counter.store(0, Ordering::Relaxed);
        }
        for stream in 0..STREAMS {
            self.shared.forwarded[stream].store(0, Ordering::Relaxed);
            self.shared.superseded[stream].store(0, Ordering::Relaxed);
        }
        *lock(&self.shared.sequencer) = Default::default();

        // Each worker zeroes its own published counters, so nothing stale is
        // published after this returns.
        let (ack_tx, ack_rx) = mpsc::channel();
        for worker in &self.workers {
            let _ = worker.send(WorkerMsg::Reset(ack_tx.clone()));
        }
        drop(ack_tx);
        for _ in &self.workers {
            // A worker that is gone (shutdown) never answers.
            let _ = ack_rx.recv_timeout(RESET_WAIT);
        }

        tracing::debug!("receiver statistics reset");
        let _ = done.send(());
    }

    /// Turns a worker's restart report into a notice and stops.
    fn handle_reports(&mut self) {
        while let Ok(report) = self.reports.try_recv() {
            // A report from an earlier run of the pipeline is obsolete.
            let Some(epoch) = self.epoch else { continue };
            if report.generation != self.generation {
                continue;
            }

            self.stop();
            let _ = self.notices.send(Notice::RestartRequested {
                epoch,
                reason: report.reason,
            });
        }
    }

    /// Tells the workers to exit.
    fn shut_workers(&self) {
        for worker in &self.workers {
            let _ = worker.send(WorkerMsg::Shutdown);
        }
    }
}

/// Position bookkeeping of one epoch run in a worker.
struct Run {
    epoch: u16,
    generation: u64,
    next_index: u64,
    restart_sent: bool,

    /// The first frame of the run was already announced in the log.
    announced: bool,
}

/// Decoding of one camera.
struct Worker {
    stream: u8,

    /// Kept to rebuild the pipeline when the counters are reset.
    policy: LossPolicy,
    pipeline: StreamPipeline,
    shared: Arc<Shared>,
    slots: Arc<FrameSlots>,
    reports: Sender<Report>,
    run: Option<Run>,

    /// Keeps floods of discard lines to one per second.
    throttle: LogThrottle,
}

impl Worker {
    /// The thread body: handles messages until shutdown.
    fn run(mut self, messages: mpsc::Receiver<WorkerMsg>) {
        let mut events: Vec<PipelineEvent> = Vec::new();

        for message in messages {
            match message {
                WorkerMsg::Start {
                    epoch,
                    generation,
                    now_ms,
                } => {
                    self.pipeline.start(now_ms);
                    self.run = Some(Run {
                        epoch,
                        generation,
                        next_index: 0,
                        restart_sent: false,
                        announced: false,
                    });
                }

                WorkerMsg::Stop => {
                    self.pipeline.stop();
                    self.run = None;
                }

                WorkerMsg::Exclude { excluded, now_ms } => {
                    self.pipeline.set_excluded(excluded, now_ms)
                }

                WorkerMsg::Reset(done) => {
                    self.pipeline = StreamPipeline::new(self.stream, self.policy);
                    self.run = None;
                    self.publish();
                    let _ = done.send(());
                }

                WorkerMsg::Event(event, now_ms) => {
                    if self.run.is_some() {
                        self.pipeline.handle(event, now_ms, &mut events);
                        self.deliver(&mut events);
                        self.publish();
                    }
                }

                WorkerMsg::Tick(now_ms) => self.tick(now_ms),

                WorkerMsg::Shutdown => return,
            }
        }
    }

    /// Loss check; reports the first restart reason of a run.
    fn tick(&mut self, now_ms: u64) {
        let Some(run) = self.run.as_mut() else { return };

        if !run.restart_sent
            && let Some(reason) = self.pipeline.check(now_ms)
        {
            // The pipeline asks to be stopped once it has requested a restart.
            self.pipeline.stop();
            run.restart_sent = true;
            let _ = self.reports.send(Report {
                generation: run.generation,
                reason,
            });
        }

        self.publish();
    }

    /// Hands decoded frames to the forwarder and tracks the frame position.
    fn deliver(&mut self, events: &mut Vec<PipelineEvent>) {
        let Some(run) = self.run.as_mut() else {
            events.clear();
            return;
        };

        for event in events.drain(..) {
            match event {
                PipelineEvent::Frame { frame, .. } => {
                    // One line per stream and epoch, to see the stream come alive.
                    if !run.announced {
                        run.announced = true;
                        tracing::info!(
                            stream = self.stream,
                            epoch = run.epoch,
                            "first frame of the epoch decoded"
                        );
                    }

                    let update = FrameUpdate {
                        stream: self.stream,
                        epoch: run.epoch,
                        frame_index: run.next_index,
                        pixels: frame.pixels,
                    };
                    run.next_index += 1;

                    // Before the slots, which drop frames the UI is not due
                    // to see, so tracking gets every frame at full rate.
                    if let Some(tap) = self.shared.tap.get() {
                        tap(&update);
                    }
                    self.slots.offer(update, &self.shared);
                }

                // A discard stands for the frames that never arrived.
                PipelineEvent::FrameDiscarded { frames, reason, .. } => {
                    run.next_index += u64::from(frames);

                    let kind = DISCARD_KINDS.get(usize::from(self.stream));
                    if let Some(kind) = kind
                        && let Some(suppressed) = self.throttle.allow(kind)
                    {
                        // A bad sensor line is a camera timing fault, not
                        // Wi-Fi loss, so it is worth a warning.
                        if reason == DiscardReason::SensorLine {
                            tracing::warn!(
                                stream = self.stream,
                                epoch = run.epoch,
                                frames,
                                suppressed,
                                "decoder discarded a frame with a bad sensor line"
                            );
                        } else {
                            tracing::debug!(
                                stream = self.stream,
                                epoch = run.epoch,
                                ?reason,
                                frames,
                                suppressed,
                                "decoder discarded frames"
                            );
                        }
                    }
                }

                PipelineEvent::ChunksLost { .. } => {}
            }
        }
    }

    /// Copies the pipeline counters where the snapshot reads them.
    fn publish(&self) {
        *lock(&self.shared.streams[usize::from(self.stream)]) = self.pipeline.stats();
    }
}

/// Forwarder thread: newest frame per stream, paced, into the bounded channel.
fn forward_frames(
    slots: &FrameSlots,
    out: &SyncSender<FrameUpdate>,
    shared: &Shared,
    min_interval: Duration,
) {
    let mut last_sent: [Option<Instant>; STREAMS] = [None; STREAMS];

    loop {
        // Take the frames whose stream is allowed to send again.
        let mut due: Vec<FrameUpdate> = Vec::new();
        {
            let mut state = lock(&slots.state);
            if state.closed {
                return;
            }

            let now = Instant::now();
            for (stream, slot) in state.frames.iter_mut().enumerate() {
                let ready = last_sent[stream].is_none_or(|t| now.duration_since(t) >= min_interval);
                if ready && let Some(frame) = slot.take() {
                    last_sent[stream] = Some(now);
                    due.push(frame);
                }
            }

            // Nothing to send: sleep until a frame arrives or the pacing allows one.
            if due.is_empty() {
                let (guard, _) = slots
                    .wake
                    .wait_timeout(state, Duration::from_millis(2))
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                drop(guard);
                continue;
            }
        }

        for frame in due {
            let stream = usize::from(frame.stream);

            match out.try_send(frame) {
                Ok(()) => {
                    shared.forwarded[stream].fetch_add(1, Ordering::Relaxed);
                }

                // The UI is behind: keep the frame for the next pass unless a
                // newer one already took its place.
                Err(TrySendError::Full(frame)) => {
                    let mut state = lock(&slots.state);
                    if state.frames[stream].is_none() {
                        state.frames[stream] = Some(frame);
                        last_sent[stream] = None;
                    } else {
                        shared.superseded[stream].fetch_add(1, Ordering::Relaxed);
                    }
                    drop(state);

                    thread::sleep(Duration::from_millis(2));
                }

                // Nobody is listening: decoding goes on, the frame is dropped.
                Err(TrySendError::Disconnected(_)) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::data::{PAYLOAD_BYTES, RECORD_BYTES};
    use protocol::{DataKey, encode_record, encrypt_record};

    use super::*;

    const EPOCH: u16 = 5;

    fn peer_addr() -> SocketAddr {
        ([127, 0, 0, 1], 40000).into()
    }

    /// A receiver thread state that follows `peer_addr()`, with workers whose
    /// messages go nowhere.
    fn receiver_thread(key: Option<DataKey>) -> ReceiverThread {
        let workers = [(); STREAMS].map(|()| mpsc::channel().0);

        ReceiverThread {
            socket: UdpSocket::bind("127.0.0.1:0").unwrap(),
            sequencer: SequencerConfig::default(),
            front: ReceiveFront::new(SequencerConfig::default()),
            throttle: LogThrottle::new(LOG_INTERVAL),
            workers,
            reports: mpsc::channel().1,
            notices: tokio::sync::mpsc::unbounded_channel().0,
            shared: Arc::new(Shared::default()),
            origin: Instant::now(),
            peer: Some(peer_addr().ip()),
            data_key: key,
            epoch: None,
            generation: 0,
            events: Vec::new(),
            early: VecDeque::new(),
        }
    }

    fn data_key() -> DataKey {
        DataKey::from_bytes([0x42; 16])
    }

    /// A plaintext record of stream 0.
    fn record(epoch: u16, sequence: u32) -> [u8; RECORD_BYTES] {
        encode_record(0, epoch, sequence, &[0xA5; PAYLOAD_BYTES])
    }

    /// The same record encrypted as the C5 sends it.
    fn sealed(epoch: u16, sequence: u32) -> [u8; RECORD_BYTES] {
        let mut bytes = record(epoch, sequence);
        encrypt_record(&mut bytes, &data_key());

        bytes
    }

    fn bad(thread: &ReceiverThread) -> u64 {
        thread.shared.bad_datagrams.load(Ordering::Relaxed)
    }

    #[test]
    fn encrypted_connection_decrypts_records_into_the_front() {
        // Property: an encrypted record from the peer is decrypted and
        // released by the front without being counted as bad.
        let mut thread = receiver_thread(Some(data_key()));
        thread.start_epoch(EPOCH);

        thread.handle_datagram(&mut sealed(EPOCH, 0), peer_addr());

        assert_eq!(thread.front.stats(0).released, 1);
        assert_eq!(bad(&thread), 0);
    }

    #[test]
    fn encrypted_connection_rejects_plaintext() {
        // Property: a plaintext record on an encrypted connection never
        // reaches the front and is counted as a bad datagram.
        let mut thread = receiver_thread(Some(data_key()));
        thread.start_epoch(EPOCH);

        thread.handle_datagram(&mut record(EPOCH, 0), peer_addr());

        assert_eq!(thread.front.stats(0).released, 0);
        assert_eq!(bad(&thread), 1);
    }

    #[test]
    fn encrypted_connection_rejects_a_wrong_key() {
        // Property: a record sealed under another key fails its CRC after
        // decryption and is counted as bad.
        let mut thread = receiver_thread(Some(data_key()));
        thread.start_epoch(EPOCH);

        let mut forged = record(EPOCH, 0);
        encrypt_record(&mut forged, &DataKey::from_bytes([0x24; 16]));
        thread.handle_datagram(&mut forged, peer_addr());

        assert_eq!(thread.front.stats(0).released, 0);
        assert_eq!(bad(&thread), 1);
    }

    #[test]
    fn plaintext_connection_rejects_encrypted_records() {
        // Property: without a data key a record with the encrypted flag set is
        // rejected as a reserved-flags datagram.
        let mut thread = receiver_thread(None);
        thread.start_epoch(EPOCH);

        thread.handle_datagram(&mut sealed(EPOCH, 0), peer_addr());
        thread.handle_datagram(&mut record(EPOCH, 0), peer_addr());

        assert_eq!(thread.front.stats(0).released, 1);
        assert_eq!(bad(&thread), 1);
    }

    #[test]
    fn foreign_source_is_dropped_before_decryption() {
        // Property: the source gate runs first; a stranger's record is counted
        // as foreign, not as bad.
        let mut thread = receiver_thread(Some(data_key()));
        thread.start_epoch(EPOCH);

        thread.handle_datagram(&mut sealed(EPOCH, 0), ([127, 0, 0, 2], 40000).into());

        assert_eq!(thread.shared.foreign_datagrams.load(Ordering::Relaxed), 1);
        assert_eq!(bad(&thread), 0);
        assert_eq!(thread.front.stats(0).released, 0);
    }

    #[test]
    fn early_records_are_kept_decrypted_and_replayed() {
        // Property: a record that overtakes EPOCH_STARTED is stored as
        // plaintext and released when its epoch starts.
        let mut thread = receiver_thread(Some(data_key()));

        thread.handle_datagram(&mut sealed(EPOCH, 0), peer_addr());
        assert_eq!(thread.early.len(), 1);
        assert!(DataRecord::parse(&thread.early[0].datagram).is_ok());

        thread.start_epoch(EPOCH);

        assert_eq!(thread.front.stats(0).released, 1);
    }
}
