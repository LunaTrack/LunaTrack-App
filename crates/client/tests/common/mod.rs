//! Shared helpers: a simulator plus clients wired together over loopback.
//!
//! The simulator broadcasts `DISCOVERY` to a fixed address, so the client's
//! discovery port is reserved first, the simulator is started against it, and
//! the client then binds that port and probes the simulator's control address.

#![allow(dead_code)]

mod metrics;
mod relay;

#[allow(unused_imports)]
pub use metrics::{ProcessMetrics, process_metrics};
#[allow(unused_imports)]
pub use relay::{Relay, Selector, Tamper};

use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use client::{
    Client, ClientConfig, ClientEvent, FrameUpdate, LogLevel, LogLine, SessionState, Timing,
    format_device_id,
};
use protocol::DeviceId;
use sim::{SimConfig, SimHandle, Simulator};
use tokio::sync::broadcast::error::TryRecvError;

/// Counter that keeps scratch directories unique inside the process.
static UNIQUE: AtomicU64 = AtomicU64::new(1);

/// The simulator's device key (public, tests only).
pub const KEY: &str = sim::DEFAULT_TEST_KEY;

/// A scratch directory removed on drop.
pub struct TempDir(pub PathBuf);

impl TempDir {
    /// A fresh, empty directory under the OS temp directory.
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "lunatrack-client-test-{tag}-{}-{}",
            std::process::id(),
            UNIQUE.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch directory");

        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Next candidate for [`reserve_port`].
static NEXT_PORT: AtomicU64 = AtomicU64::new(0);

/// A free loopback UDP port below the OS's ephemeral range, so no ephemeral
/// socket of this or another test can be handed the same port meanwhile.
pub fn reserve_port() -> u16 {
    const FIRST: u64 = 20_000;
    const SPAN: u64 = 20_000;

    // Spread test processes over the range to avoid needless collisions.
    let start = u64::from(std::process::id()) % SPAN;

    loop {
        let offset = (start + NEXT_PORT.fetch_add(1, Ordering::Relaxed)) % SPAN;
        let port = u16::try_from(FIRST + offset).expect("port in range");

        if UdpSocket::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

/// The simulator's device id.
pub fn sim_id() -> DeviceId {
    sim::DEFAULT_DEVICE_ID
}

/// A simulator on loopback that broadcasts to `discovery_port`.
pub fn start_sim(
    discovery_port: u16,
    store: Option<PathBuf>,
    tweak: impl FnOnce(&mut SimConfig),
) -> SimHandle {
    let mut config = SimConfig {
        control_bind: "127.0.0.1:0".parse().expect("address"),
        discovery_target: SocketAddr::from(([127, 0, 0, 1], discovery_port)),
        discovery_interval_ms: 200,
        command_delay_ms: 20,
        idle_timeout_ms: 1500,
        fps: Some(20.0),
        session_store: store,
        ..SimConfig::default()
    };
    tweak(&mut config);

    Simulator::spawn(config).expect("spawn simulator")
}

/// A client configuration with short timers, bound to loopback.
pub fn client_config(state_dir: &Path, discovery_port: u16, sim_addr: SocketAddr) -> ClientConfig {
    ClientConfig {
        discovery_bind: SocketAddr::from(([127, 0, 0, 1], discovery_port)),
        probe_target: sim_addr,
        control_bind: "127.0.0.1:0".parse().expect("address"),
        data_bind: "127.0.0.1:0".parse().expect("address"),
        pc_name: "test-pc".to_owned(),
        ping_interval_ms: 150,
        offline_after_missed_pings: 3,
        frame_rate_limit_hz: 1000.0,
        state_dir: state_dir.to_path_buf(),
        timing: Timing {
            retransmit_ms: vec![50, 100, 200, 400],
            reconnect_interval_ms: 300,
            nonce_max_age_ms: 300,
            discovery_expiry_ms: 5000,
            discovery_wait_ms: 2000,
            stats_interval_ms: 50,
            summary_interval_ms: 10_000,
            ..Timing::default()
        },
        ..ClientConfig::default()
    }
}

/// Prints the client's log to stderr when `LUNATRACK_TEST_LOG` holds a filter,
/// for example `LUNATRACK_TEST_LOG=client=debug cargo test -p client -- --nocapture`.
/// Without the variable the tests stay silent.
pub fn init_logging() {
    static ONCE: Once = Once::new();

    ONCE.call_once(|| {
        let Ok(filter) = std::env::var("LUNATRACK_TEST_LOG") else {
            return;
        };

        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr)
            .try_init();
    });
}

/// Starts a client with the standard test configuration.
pub async fn start_client(
    state_dir: &Path,
    discovery_port: u16,
    sim_addr: SocketAddr,
    tweak: impl FnOnce(&mut ClientConfig),
) -> Client {
    init_logging();

    let mut config = client_config(state_dir, discovery_port, sim_addr);
    tweak(&mut config);

    Client::start(config).await.expect("start client")
}

/// Waits until `condition` holds; panics with `what` after `limit`.
pub async fn wait_for(limit: Duration, what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;

    while Instant::now() < deadline {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert!(condition(), "timed out waiting for {what}");
}

/// The simulator is listed (discovered) by `client`.
pub fn sees_sim(client: &Client) -> bool {
    let id = format_device_id(&sim_id());

    client
        .devices()
        .iter()
        .any(|d| d.device_id == id && d.discovered)
}

/// The session is `Connected`.
pub fn is_connected(client: &Client) -> bool {
    matches!(client.session().state, SessionState::Connected { .. })
}

/// The session is `Offline`.
pub fn is_offline(client: &Client) -> bool {
    matches!(client.session().state, SessionState::Offline)
}

/// The epoch the session is decoding, if any.
pub fn epoch_of(client: &Client) -> Option<u16> {
    match client.session().state {
        SessionState::Connected { epoch, .. } => epoch,
        _ => None,
    }
}

/// Frames taken from the client's channel, kept per stream.
pub struct FrameLog {
    receiver: Receiver<FrameUpdate>,
    pub frames: Vec<FrameUpdate>,
}

impl FrameLog {
    pub fn new(receiver: Receiver<FrameUpdate>) -> Self {
        Self {
            receiver,
            frames: Vec::new(),
        }
    }

    /// Moves everything queued in the channel into the log.
    pub fn pump(&mut self) {
        while let Ok(frame) = self.receiver.try_recv() {
            self.frames.push(frame);
        }
    }

    /// Frames of `stream` so far.
    pub fn count(&self, stream: u8) -> usize {
        self.frames.iter().filter(|f| f.stream == stream).count()
    }

    /// Frames of `stream` and `epoch` so far.
    pub fn count_in_epoch(&self, stream: u8, epoch: u16) -> usize {
        self.frames
            .iter()
            .filter(|f| f.stream == stream && f.epoch == epoch)
            .count()
    }

    /// Waits until `condition` holds, pumping the channel meanwhile.
    pub async fn until(
        &mut self,
        limit: Duration,
        what: &str,
        mut condition: impl FnMut(&Self) -> bool,
    ) {
        let deadline = Instant::now() + limit;

        while Instant::now() < deadline {
            self.pump();
            if condition(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        self.pump();
        assert!(condition(self), "timed out waiting for {what}");
    }
}

/// The client's log lines, collected so a test can look for one.
pub struct LogWatch {
    receiver: tokio::sync::broadcast::Receiver<ClientEvent>,
    pub lines: Vec<LogLine>,
}

impl LogWatch {
    /// Starts listening; earlier lines are not replayed.
    pub fn new(client: &Client) -> Self {
        Self {
            receiver: client.subscribe(),
            lines: Vec::new(),
        }
    }

    /// Moves everything queued into `lines`.
    pub fn pump(&mut self) {
        loop {
            match self.receiver.try_recv() {
                Ok(ClientEvent::Log(line)) => self.lines.push(line),
                Ok(_) | Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
    }

    /// Lines of `level` that contain `text`.
    pub fn count(&mut self, level: LogLevel, text: &str) -> usize {
        self.pump();

        self.lines
            .iter()
            .filter(|line| line.level == level && line.message.contains(text))
            .count()
    }
}

/// How far a frame's `frame_index` lags the simulator's true frame number.
///
/// After a discard the client only estimates how many frames were lost, so
/// the label may be off by a frame or two for the rest of the epoch
/// (`docs/app-backend.md`, 8.3). The pixels still have to equal the reference
/// reconstruction of some frame within `max` of the label; `None` means they
/// match none, that is, the frame is corrupt.
pub fn frame_drift(frame: &FrameUpdate, max: i64) -> Option<i64> {
    // The common cases first: exact, then the nearest labels.
    (0..=max)
        .flat_map(|d| [d, -d])
        .find(|&k| drift_is(frame, k))
}

/// Whether the frame's pixels equal the reference frame `k` away from its label.
pub fn drift_is(frame: &FrameUpdate, k: i64) -> bool {
    let Some(index) = i64::try_from(frame.frame_index)
        .ok()
        .and_then(|label| u64::try_from(label + k).ok())
    else {
        return false;
    };

    frame.pixels == codec::reconstruct(&sim::synthetic_frame(frame.stream, index))
}

/// `Some(by)` while the session is `TakenOver`, else `None`.
pub fn taken_over_by(client: &Client) -> Option<Option<String>> {
    match client.session().state {
        SessionState::TakenOver { by } => Some(by),
        _ => None,
    }
}
