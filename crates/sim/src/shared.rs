//! State shared between the control thread, the data thread and the handle.

use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, PoisonError};

use protocol::{CaptureState, DataKey, Event, LogChunk};

use crate::config::{CameraBehavior, FaultConfig, LogSink};

/// Counters and live state of a running simulator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimStats {
    /// Datagrams actually sent per stream (duplicates included, drops not).
    pub records_sent: [u64; 3],

    /// Frames encoded per stream in the current and earlier epochs.
    pub frames_encoded: [u64; 3],

    /// Records withheld by `drop_rate`, plus records held for reordering that
    /// were lost when their run ended.
    pub records_dropped: u64,

    /// Extra copies sent by `duplicate_rate`.
    pub records_duplicated: u64,

    /// Records delayed behind their successor by `reorder_rate`.
    pub records_reordered: u64,

    /// Records encrypted before sending (duplicates and corrupted copies are
    /// counted once, when they are encrypted).
    pub records_encrypted: u64,

    /// Records sent with a corrupted CRC.
    pub records_crc_corrupted: u64,

    /// Records sent with a flipped payload bit and a repaired CRC.
    pub records_bit_flipped: u64,

    /// Data socket errors (send failures, socket creation failures).
    pub data_send_errors: u64,

    /// Current capture epoch (0 until the first START).
    pub epoch: u16,

    /// Current capture state.
    pub capture_state: CaptureState,

    /// Whether a PC connection is active.
    pub connected: bool,

    /// Accepted handshakes.
    pub handshakes_accepted: u64,

    /// Rejected handshakes.
    pub handshakes_rejected: u64,

    /// Control datagrams dropped without a reply: malformed, forged, from the
    /// wrong endpoint, replayed without a cached response, ignored while
    /// `silent`, or a `PROBE` that names another device or comes less than
    /// 100 ms after the previous one from the same source.
    pub control_dropped: u64,

    /// Control responses withheld by `drop_control_reply_rate`.
    pub replies_dropped: u64,

    /// Session requests handled (new transactions only).
    pub requests_handled: u64,

    /// `DISCOVERY` datagrams sent (broadcast and unicast).
    pub discoveries_sent: u64,

    /// `PROBE` datagrams answered.
    pub probes_answered: u64,

    /// Connections that ended (takeover, idle timeout).
    pub connections_ended: u64,

    /// Session store write failures. The session stays valid in memory.
    pub store_write_errors: u64,

    /// Per-run data socket bind failures (capture runs without data).
    pub data_bind_errors: u64,
}

impl Default for SimStats {
    fn default() -> Self {
        Self {
            records_sent: [0; 3],
            frames_encoded: [0; 3],
            records_dropped: 0,
            records_duplicated: 0,
            records_reordered: 0,
            records_encrypted: 0,
            records_crc_corrupted: 0,
            records_bit_flipped: 0,
            data_send_errors: 0,
            epoch: 0,
            capture_state: CaptureState::Stopped,
            connected: false,
            handshakes_accepted: 0,
            handshakes_rejected: 0,
            control_dropped: 0,
            replies_dropped: 0,
            requests_handled: 0,
            discoveries_sent: 0,
            probes_answered: 0,
            connections_ended: 0,
            store_write_errors: 0,
            data_bind_errors: 0,
        }
    }
}

/// What the data thread should be doing.
#[derive(Clone, Debug, Default)]
pub(crate) struct DataCtl {
    /// Bumped on every change, so the data thread restarts its encoders.
    pub generation: u64,

    /// Epoch and destination while capture runs; `None` while stopped.
    pub run: Option<(u16, SocketAddr)>,

    /// Key of the encrypted records of the current run; `None` sends
    /// plaintext.
    pub key: Option<DataKey>,

    /// Frames per second of each stream while the run lasts: the cameras'
    /// `FRAME_RATE` when the run started.
    pub rates: [f32; 3],
}

/// Everything the threads share.
pub(crate) struct Shared {
    pub stats: Mutex<SimStats>,
    pub faults: Mutex<FaultConfig>,
    pub data: Mutex<DataCtl>,
    pub shutdown: AtomicBool,
    pub log: Option<LogSink>,

    /// How each camera behaves now.
    pub cameras: Mutex<[CameraBehavior; 3]>,

    /// Whether the AG32 leaves each camera out of capture.
    pub left_out: Mutex<[bool; 3]>,

    /// Events a test asked for, sent on the next tick to the connected PC.
    pub events: Mutex<Vec<Event>>,

    /// Stored-log chunks to push to the connected PC.
    pub log_chunks: Mutex<Vec<LogChunk>>,
}

/// Locks a mutex, ignoring poisoning: the guarded data are plain counters and
/// settings that stay consistent even if another thread panicked.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Creates the shared state.
    pub fn new(faults: FaultConfig, cameras: [CameraBehavior; 3], log: Option<LogSink>) -> Self {
        Self {
            stats: Mutex::new(SimStats::default()),
            faults: Mutex::new(faults.sanitized()),
            data: Mutex::new(DataCtl::default()),
            shutdown: AtomicBool::new(false),
            log,
            cameras: Mutex::new(cameras),
            left_out: Mutex::new([false; 3]),
            events: Mutex::new(Vec::new()),
            log_chunks: Mutex::new(Vec::new()),
        }
    }

    /// Applies `update` to the counters.
    pub fn stat(&self, update: impl FnOnce(&mut SimStats)) {
        update(&mut lock(&self.stats));
    }

    /// Whether capture runs.
    pub fn is_running(&self) -> bool {
        lock(&self.stats).capture_state == CaptureState::Running
    }

    /// Whether each camera sends records: it works and is in capture.
    pub fn streaming(&self) -> [bool; 3] {
        let cameras = *lock(&self.cameras);
        let left_out = *lock(&self.left_out);

        std::array::from_fn(|c| cameras[c] == CameraBehavior::Working && !left_out[c])
    }

    /// Snapshot of the fault settings.
    pub fn faults(&self) -> FaultConfig {
        *lock(&self.faults)
    }

    /// Points the data thread at a new run (or stops it with `None`). `key`
    /// is the connection's data key when its records are encrypted. `rates`
    /// are the frame rates of the three streams, read once per run.
    pub fn set_run(&self, run: Option<(u16, SocketAddr)>, key: Option<DataKey>, rates: [f32; 3]) {
        let mut ctl = lock(&self.data);
        ctl.generation += 1;
        ctl.run = run;
        ctl.key = key;
        ctl.rates = rates;
    }

    /// Emits one event line if a sink is configured.
    pub fn log(&self, message: &str) {
        if let Some(sink) = &self.log {
            (sink.0)(message);
        }
    }
}
