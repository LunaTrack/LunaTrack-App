//! Sends calibrated values as OSC over UDP, in the format the VRCFaceTracking
//! Babble module reads.
//!
//! The engine never waits for the network. [`OscSender::publish`] copies the
//! latest values into a slot under a lock, and the `tracking-output` thread reads
//! that slot and sends, so socket work can't add jitter to the engine. The thread
//! blocks while output is off, so an idle app costs nothing.

use std::collections::VecDeque;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use byteorder::{BigEndian, ByteOrder};
use calib::{AxisKey, Outputs};
use serde::{Deserialize, Serialize};

use crate::axes::{AXES, OscOutput};

/// Most send rounds per second. Cameras run at 25 to 60 fps, and every round is
/// 60-odd datagrams, so more rounds would only add load.
pub const MAX_SEND_HZ: f64 = 60.0;

/// How long a failed host lookup waits before the next try.
const RETRY: Duration = Duration::from_secs(5);

/// How far back `rate_hz` counts rounds.
const RATE_WINDOW: Duration = Duration::from_secs(2);

/// How long after the last sent round `sending` stays true.
const SENDING_WINDOW: Duration = Duration::from_secs(1);

/// Characters a prefix can't contain, besides spaces. They are special in OSC address patterns.
const PREFIX_FORBIDDEN: &str = "#*,?[]{}";

/// The time between two rounds at the most.
fn round_period() -> Duration {
    Duration::from_secs_f64(1.0 / MAX_SEND_HZ)
}

/// The key of each registry row, built once because an `AxisKey` allocates.
static KEYS: LazyLock<Vec<AxisKey>> = LazyLock::new(|| {
    AXES.iter()
        .map(|def| AxisKey::new(def.item, def.side, def.axis))
        .collect()
});

/// Appends one OSC message holding one float: the address, NUL-padded to 4 bytes,
/// then ",f" padded (",f\0\0"), then the big-endian float.
pub fn encode_float(address: &str, value: f32, out: &mut Vec<u8>) {
    push_padded(out, address.as_bytes());
    push_padded(out, b",f");

    // OSC carries floats big-endian, whatever the host's byte order.
    let mut bytes = [0_u8; 4];
    BigEndian::write_f32(&mut bytes, value);
    out.extend_from_slice(&bytes);
}

/// Appends `text` followed by NUL bytes, to a multiple of four. OSC always has at
/// least one NUL, so a length that is already a multiple still gets four.
fn push_padded(out: &mut Vec<u8>, text: &[u8]) {
    out.extend_from_slice(text);

    let padding = 4 - text.len() % 4;
    out.extend(std::iter::repeat_n(0_u8, padding));
}

/// Where and whether OSC goes out. Sending is off by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OutputSettings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,

    /// Put before each address, such as `/tracking`.
    pub prefix: String,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".to_owned(),
            port: 8888,
            prefix: String::new(),
        }
    }
}

impl OutputSettings {
    /// Checks and tidies what the user typed. Trims `host` and `prefix`, and drops
    /// the trailing '/' of the prefix, so no address gets a double slash. The
    /// errors are for the user.
    pub fn normalized(self) -> Result<Self, String> {
        let host = self.host.trim().to_owned();
        if host.is_empty() {
            return Err(
                "Enter the host the face tracking module runs on, such as 127.0.0.1.".to_owned(),
            );
        }

        if self.port == 0 {
            return Err("The port must be from 1 to 65535.".to_owned());
        }

        let prefix = self.prefix.trim().trim_end_matches('/').to_owned();

        // An empty prefix is valid: it means the addresses go out as they are.
        if !prefix.is_empty() {
            if !prefix.starts_with('/') {
                return Err("The prefix must start with '/', such as /tracking.".to_owned());
            }

            if prefix
                .chars()
                .any(|c| c.is_whitespace() || PREFIX_FORBIDDEN.contains(c))
            {
                return Err(format!(
                    "The prefix can't contain spaces or any of {}.",
                    PREFIX_FORBIDDEN
                        .chars()
                        .map(String::from)
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
        }

        Ok(Self {
            enabled: self.enabled,
            host,
            port: self.port,
            prefix,
        })
    }
}

/// What the output is doing, for the Tracking page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputStatus {
    /// Whether values went out in the last second.
    pub sending: bool,

    /// Send rounds per second, over the last 2 seconds.
    pub rate_hz: f32,

    /// Why values can't be sent, such as a host that doesn't resolve.
    pub error: Option<String>,
}

/// The latest values, and what the thread waits for. Publishing and the thread share
/// this lock, so it is held only for copying or for a wait.
struct Latest {
    /// One per registry row: the value to send, or `None` when nothing is sent.
    values: Vec<Option<f32>>,

    /// Bumped by each publish, so the thread knows there are new values.
    seq: u64,

    /// Bumped by each configure, so the thread knows to adopt the settings.
    config_seq: u64,

    /// Set by `stop`.
    stop: bool,
}

/// What the thread reports for `status`.
#[derive(Default)]
struct Report {
    last_sent: Option<Instant>,

    /// Times of the rounds that sent, within the rate window.
    rounds: VecDeque<Instant>,
    error: Option<String>,
}

/// The state the handle and the thread share.
struct SenderShared {
    /// Whether output is on. `publish` reads this without the lock, so a disabled
    /// engine pays for one atomic read.
    enabled: AtomicBool,
    settings: Mutex<OutputSettings>,
    latest: Mutex<Latest>,
    wake: Condvar,
    report: Mutex<Report>,
}

/// Owns the output thread and the latest values it sends.
pub struct OscSender {
    shared: Arc<SenderShared>,

    /// Makes `spawn` start the thread once.
    started: AtomicBool,

    /// Taken by `stop`.
    thread: Mutex<Option<(JoinHandle<()>, Receiver<()>)>>,
}

impl Default for OscSender {
    fn default() -> Self {
        Self::new()
    }
}

impl OscSender {
    /// A sender with output off. The thread starts with [`Self::spawn`].
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SenderShared {
                enabled: AtomicBool::new(false),
                settings: Mutex::new(OutputSettings::default()),
                latest: Mutex::new(Latest {
                    values: vec![None; AXES.len()],
                    seq: 0,
                    config_seq: 0,
                    stop: false,
                }),
                wake: Condvar::new(),
                report: Mutex::new(Report::default()),
            }),
            started: AtomicBool::new(false),
            thread: Mutex::new(None),
        }
    }

    /// Starts the thread. Later calls change nothing.
    pub fn spawn(&self) -> io::Result<()> {
        if self.started.swap(true, Ordering::AcqRel) {
            return Ok(());
        }

        let (done, finished) = mpsc::channel();
        let shared = Arc::clone(&self.shared);
        let handle = thread::Builder::new()
            .name("tracking-output".to_owned())
            .spawn(move || {
                run(&shared);

                // The thread's state is gone by now, so waiting for this means it ended.
                let _ = done.send(());
            })?;

        *lock(&self.thread) = Some((handle, finished));

        Ok(())
    }

    /// Adopts new settings at once. The thread drops its socket and connects again,
    /// and a disabled sender sends nothing.
    pub fn configure(&self, settings: OutputSettings) {
        // Set before the thread is told, so it never reads a stale flag.
        self.shared
            .enabled
            .store(settings.enabled, Ordering::Release);
        *lock(&self.shared.settings) = settings;

        let mut latest = lock(&self.shared.latest);
        latest.config_seq = latest.config_seq.wrapping_add(1);
        drop(latest);

        self.shared.wake.notify_all();
    }

    /// Stores the latest values for the thread to send. Called from the engine's tick,
    /// so it does no socket work and, while output is off, does nothing at all.
    pub fn publish(&self, outputs: &Outputs) {
        if !self.shared.enabled.load(Ordering::Acquire) {
            return;
        }

        let mut guard = lock(&self.shared.latest);
        let latest = &mut *guard;

        // A value counts only while its axis is active and it is a number.
        for (value, key) in latest.values.iter_mut().zip(KEYS.iter()) {
            *value = outputs
                .get(key)
                .filter(|output| output.active && output.final_value.is_finite())
                .map(|output| output.final_value);
        }

        latest.seq = latest.seq.wrapping_add(1);
        drop(guard);

        self.shared.wake.notify_all();
    }

    /// What the output is doing. Off gives the default status.
    pub fn status(&self) -> OutputStatus {
        if !self.shared.enabled.load(Ordering::Acquire) {
            return OutputStatus::default();
        }

        let now = Instant::now();
        let mut report = lock(&self.shared.report);

        while report
            .rounds
            .front()
            .is_some_and(|&at| now.saturating_duration_since(at) > RATE_WINDOW)
        {
            report.rounds.pop_front();
        }

        OutputStatus {
            sending: report
                .last_sent
                .is_some_and(|at| now.saturating_duration_since(at) < SENDING_WINDOW),
            rate_hz: report.rounds.len() as f32 / RATE_WINDOW.as_secs_f32(),
            error: report.error.clone(),
        }
    }

    /// Ends the thread, waiting up to `timeout`. Returns whether it ended. Nothing is
    /// sent after this returns true.
    pub fn stop(&self, timeout: Duration) -> bool {
        lock(&self.shared.latest).stop = true;
        self.shared.wake.notify_all();

        let Some((handle, finished)) = lock(&self.thread).take() else {
            return true;
        };

        match finished.recv_timeout(timeout) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                let _ = handle.join();

                true
            }
            Err(RecvTimeoutError::Timeout) => false,
        }
    }
}

/// One UDP socket and where it sends, with the buffers reused between datagrams.
struct Link {
    socket: UdpSocket,
    target: SocketAddr,

    /// The address with the prefix, rebuilt for each datagram.
    name: String,
    datagram: Vec<u8>,

    /// Whether a datagram went out in the current round.
    sent: bool,

    /// The last send error in the current round.
    failure: Option<io::Error>,
}

impl Link {
    fn new(socket: UdpSocket, target: SocketAddr) -> Self {
        Self {
            socket,
            target,
            name: String::new(),
            datagram: Vec::new(),
            sent: false,
            failure: None,
        }
    }

    /// Sends one float to `prefix + address`. Unlike a connected socket, this keeps
    /// working while nothing listens at the target.
    fn send(&mut self, prefix: &str, address: &str, value: f32) {
        self.name.clear();
        self.name.push_str(prefix);
        self.name.push_str(address);

        self.datagram.clear();
        encode_float(&self.name, value, &mut self.datagram);

        match self.socket.send_to(&self.datagram, self.target) {
            Ok(_) => self.sent = true,

            // Windows reports this when nothing listens at the target, which is normal
            // while the face tracking module is closed.
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
            Err(error) => self.failure = Some(error),
        }
    }
}

/// Resolves the host and binds a socket of the same family. Runs on the output
/// thread, because a lookup can block.
fn open(settings: &OutputSettings) -> Result<Link, String> {
    let not_found = || format!("can't find the host {}", settings.host);

    let addresses: Vec<SocketAddr> = (settings.host.as_str(), settings.port)
        .to_socket_addrs()
        .map_err(|_| not_found())?
        .collect();

    // IPv4 first, since the face tracking module listens there in practice.
    let target = addresses
        .iter()
        .copied()
        .find(SocketAddr::is_ipv4)
        .or_else(|| addresses.first().copied())
        .ok_or_else(not_found)?;

    let bind = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket =
        UdpSocket::bind(bind).map_err(|error| format!("can't open a UDP socket: {error}"))?;

    Ok(Link::new(socket, target))
}

/// The thread's own state: the settings it applied, and the link they made.
#[derive(Default)]
struct Thread {
    applied: OutputSettings,
    link: Option<Link>,

    /// When the last lookup failed, for the retry.
    failed_at: Option<Instant>,

    /// The configuration version this thread has adopted.
    config_seen: u64,

    /// The value version of the last round.
    seq_seen: u64,
    last_round: Option<Instant>,

    /// The newest values, copied out of the lock for each round.
    values: Vec<Option<f32>>,
}

/// The thread's loop. It sleeps unless it has a configuration to adopt, a link to
/// make, a round to send, or a stop to see.
fn run(shared: &SenderShared) {
    let mut thread = Thread::default();

    loop {
        let (stop, config, seq) = {
            let latest = lock(&shared.latest);

            (latest.stop, latest.config_seq, latest.seq)
        };
        if stop {
            break;
        }

        if config != thread.config_seen {
            thread.config_seen = config;
            thread.reconfigure(shared);

            continue;
        }

        if !thread.applied.enabled {
            pause(shared, config, None, None);

            continue;
        }

        if thread.link.is_none() {
            match thread.failed_at {
                Some(failed) => {
                    let wait =
                        RETRY.saturating_sub(Instant::now().saturating_duration_since(failed));

                    if wait.is_zero() {
                        thread.connect(shared);
                    } else {
                        pause(shared, config, None, Some(wait));
                    }
                }
                None => thread.connect(shared),
            }

            continue;
        }

        if seq == thread.seq_seen {
            pause(shared, config, Some(seq), None);

            continue;
        }

        // Rounds are spaced, so new values wait for the rate limit rather than
        // going out in a burst.
        let now = Instant::now();
        let wait = thread.last_round.map_or(Duration::ZERO, |last| {
            round_period().saturating_sub(now.saturating_duration_since(last))
        });

        if wait.is_zero() {
            thread.round(shared);
        } else {
            pause(shared, config, None, Some(wait));
        }
    }
}

impl Thread {
    /// Adopts the shared settings. Changed settings drop the link, and make a new one
    /// when output is on.
    fn reconfigure(&mut self, shared: &SenderShared) {
        let settings = lock(&shared.settings).clone();
        if settings == self.applied {
            return;
        }

        self.applied = settings;
        self.link = None;
        self.failed_at = None;

        if self.applied.enabled {
            self.connect(shared);
        } else {
            lock(&shared.report).error = None;
        }
    }

    /// Makes the link to the applied host. A failed lookup sets the error and is
    /// tried again after [`RETRY`].
    fn connect(&mut self, shared: &SenderShared) {
        match open(&self.applied) {
            Ok(link) => {
                self.link = Some(link);
                self.failed_at = None;

                lock(&shared.report).error = None;
            }
            Err(message) => {
                self.failed_at = Some(Instant::now());

                lock(&shared.report).error = Some(message);
            }
        }
    }

    /// Sends one round with the newest values.
    fn round(&mut self, shared: &SenderShared) {
        let seq = {
            let latest = lock(&shared.latest);

            self.values.clear();
            self.values.extend_from_slice(&latest.values);

            latest.seq
        };

        let now = Instant::now();
        self.seq_seen = seq;
        self.last_round = Some(now);

        let Some(link) = self.link.as_mut() else {
            return;
        };
        let prefix = self.applied.prefix.as_str();
        link.sent = false;
        link.failure = None;

        for (def, value) in AXES.iter().zip(&self.values) {
            let Some(value) = *value else {
                continue;
            };

            match def.osc {
                OscOutput::Direct(address) => link.send(prefix, address, value),
                OscOutput::Positive(address) => link.send(prefix, address, value.max(0.0)),

                // Both directions go out every round, so neither keeps an old value.
                OscOutput::Split { positive, negative } => {
                    link.send(prefix, positive, value.max(0.0));
                    link.send(prefix, negative, (-value).max(0.0));
                }
            }
        }

        let mut report = lock(&shared.report);
        if link.sent {
            report.last_sent = Some(now);
            report.rounds.push_back(now);
        }

        // A round with no send error clears an earlier one.
        report.error = link
            .failure
            .as_ref()
            .map(|error| format!("can't send to {}: {error}", self.applied.host));
    }
}

/// Sleeps while the state is the one this thread has seen. It wakes at `timeout`, or
/// early when the settings change, the thread stops, or, when `seq` is given, a new
/// value is published. Without `seq`, new values don't wake it.
fn pause(shared: &SenderShared, config: u64, seq: Option<u64>, timeout: Option<Duration>) {
    let latest = lock(&shared.latest);
    let unchanged = |latest: &mut Latest| {
        !latest.stop && latest.config_seq == config && seq.is_none_or(|seq| latest.seq == seq)
    };

    // The guard comes back from the wait, and is dropped at once because only the sleep matters.
    match timeout {
        Some(timeout) => drop(shared.wake.wait_timeout_while(latest, timeout, unchanged)),
        None => drop(shared.wake.wait_while(latest, unchanged)),
    }
}

/// Locks, ignoring poisoning: a panic elsewhere must not stop the output.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Property: an address is written with NUL padding to a multiple of four, then ",f\0\0", then the float big-endian.
    #[test]
    fn encodes_the_golden_bytes() {
        let mut out = Vec::new();
        encode_float("/a", 1.0, &mut out);

        assert_eq!(out, b"/a\0\0,f\0\0\x3f\x80\0\0");
    }

    // Property: each address length pads to the next multiple of four with at least one NUL, so the tag always starts on a four-byte boundary.
    #[test]
    fn pads_addresses_of_every_length() {
        // Each row is an address and the length of its padded field.
        let cases = [("/", 4), ("/a", 4), ("/ab", 4), ("/abc", 8)];

        for (address, padded) in cases {
            let mut out = Vec::new();
            encode_float(address, 0.0, &mut out);

            assert_eq!(
                out.len() % 4,
                0,
                "{address} gives a message of {} bytes",
                out.len()
            );
            assert_eq!(&out[..address.len()], address.as_bytes());
            assert!(out[address.len()..padded].iter().all(|&byte| byte == 0));
            assert_eq!(&out[padded..padded + 4], b",f\0\0", "tag after {address}");
        }
    }

    // Property: a negative value keeps its sign bit, so it is not sent as its magnitude.
    #[test]
    fn writes_a_negative_float_big_endian() {
        let mut out = Vec::new();
        encode_float("/a", -0.5, &mut out);

        assert_eq!(&out[8..], (-0.5_f32).to_be_bytes());
    }

    // Property: a prefix and host are trimmed and a trailing slash is dropped, so the joined address has no double slash.
    #[test]
    fn normalizes_what_the_user_typed() {
        let settings = OutputSettings {
            enabled: true,
            host: "  10.0.0.2 ".to_owned(),
            port: 9000,
            prefix: " /tracking/ ".to_owned(),
        };

        let normalized = settings.normalized().expect("valid settings");

        assert_eq!(normalized.host, "10.0.0.2");
        assert_eq!(normalized.prefix, "/tracking");
        assert!(normalized.enabled);
        assert_eq!(normalized.port, 9000);
    }

    // Property: the defaults are valid and come back unchanged.
    #[test]
    fn defaults_pass_unchanged() {
        assert_eq!(
            OutputSettings::default().normalized(),
            Ok(OutputSettings::default())
        );
    }

    // Property: an empty prefix is valid and stays empty.
    #[test]
    fn empty_prefix_is_valid() {
        let settings = OutputSettings {
            prefix: "  ".to_owned(),
            ..OutputSettings::default()
        };

        assert_eq!(settings.normalized().map(|s| s.prefix), Ok(String::new()));
    }

    // Property: each invalid setting is refused with a message, and no value is accepted silently.
    #[test]
    fn refuses_invalid_settings() {
        let with = |host: &str, port: u16, prefix: &str| OutputSettings {
            host: host.to_owned(),
            port,
            prefix: prefix.to_owned(),
            ..OutputSettings::default()
        };

        assert!(with("  ", 8888, "").normalized().is_err(), "empty host");
        assert!(with("127.0.0.1", 0, "").normalized().is_err(), "port 0");
        assert!(
            with("127.0.0.1", 8888, "tracking").normalized().is_err(),
            "no slash"
        );
        assert!(
            with("127.0.0.1", 8888, "/a b").normalized().is_err(),
            "space"
        );

        for bad in ['#', '*', ',', '?', '[', ']', '{', '}'] {
            let prefix = format!("/a{bad}");

            assert!(
                with("127.0.0.1", 8888, &prefix).normalized().is_err(),
                "{bad} in a prefix"
            );
        }
    }

    // Property: a prefix of only slashes is an empty prefix, not an invalid one.
    #[test]
    fn a_lone_slash_prefix_is_empty() {
        let settings = OutputSettings {
            prefix: "/".to_owned(),
            ..OutputSettings::default()
        };

        assert_eq!(settings.normalized().map(|s| s.prefix), Ok(String::new()));
    }
}
