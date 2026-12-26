//! Control thread: the server side of `CONTROL_UDP.md` (discovery, handshake,
//! session requests, liveness, `LOG` and `EVENT`).
//!
//! Decisions that the specification leaves open:
//!
//! - `STATUS` answers the 62-byte result of the specification with real
//!   capture state, epoch and `data_flags`. `forwarded` counts the records the
//!   simulator sent since the last `START_CAPTURE` or `RESTART_CAPTURE`; the C5
//!   and AG32 error counters are 0, the cameras read present and configured
//!   (unless [`CameraBehavior`](crate::CameraBehavior) makes one dead), and the
//!   Wi-Fi fields are fixed (-50 dBm, channel 36, HE20).
//! - `START_CAPTURE` while capture is running behaves like `RESTART_CAPTURE`
//!   (a new epoch).
//! - While a state change is pending the capture state reads `STARTING` or
//!   `STOPPING` and no data is sent. Only `START_CAPTURE`, `STOP_CAPTURE`,
//!   `RESTART_CAPTURE` and `REBOOT_AG32` take simulated AG32 time; every
//!   other request is answered at once, but a second state-changing request
//!   during a pending one still gets `BUSY`.
//! - Every response carries attempt 1. A duplicate request is answered with
//!   the cached bytes, so the replay is byte-identical.
//! - The `DATA_ENCRYPTION` policy is read at the handshake; the connection
//!   keeps its `data_flags` even if the policy changes later. `REBOOT_AG32`
//!   on an encrypted connection answers `ACK` at once and ends the
//!   connection, as the specification says (the AG32 boot is instant then);
//!   a plaintext one gets its `ACK` at once too, and `AG32_REBOOTED` after
//!   the simulated AG32 time.
//! - `REBOOT`, `ENTER_SETUP` and `FACTORY_RESET` answer `ACK` and then end the
//!   connection at once, as a restarting C5 would. The first two reload the
//!   saved settings; the last wipes sessions and settings. The latter two go
//!   silent for `setup_silence_ms`.
//! - `LOG` and `EVENT` use a per-connection txid counter from 1, flags 0 and
//!   attempt 1, and are sent once without caching. The fault setting
//!   `drop_control_reply_rate` loses them like any other control datagram.

mod requests;

use std::collections::{HashMap, VecDeque};
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use protocol::{
    Auth, C2S, CaptureState, ConnKey, ControlType, DATA_FLAG_ENCRYPTED, DataKey, DeviceId,
    EndingReason, Event, HandshakeMode, HandshakeRequest, HandshakeResponse, Header, LOG_PART_MORE,
    LogLevel, LogLine, LogSource, MAX_LOG_LINE_BYTES, MAX_LOG_PART_BYTES, Nonce, ReasonCode,
    ReplayVerdict, ReplayWindow, S2C, SessionId, SessionRequest, decode_c2s, derive_conn_key,
    derive_data_key, derive_session_key, device_param, encode_s2c, verify_handshake,
    verify_message,
};
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::config::{SimConfig, chance, secure_fill};
use crate::params::{NO_DETAIL, ParamStore};
use crate::shared::{Shared, lock};
use crate::store::SessionStore;
use crate::update::UpdateCtl;

/// Largest datagram we accept; the protocol maximum is 12 + 96 + 16.
const RX_BUFFER: usize = 2048;

/// Pause between polls of the non-blocking socket, which is also the timer
/// resolution.
const POLL: Duration = Duration::from_millis(1);

/// Number of recently issued `c5_nonce` values that stay valid.
const NONCE_SLOTS: usize = 3;

/// Lifetime of an issued nonce.
const NONCE_LIFETIME: Duration = Duration::from_secs(10);

/// How long responses are cached for retransmissions.
const CACHE_LIFETIME: Duration = Duration::from_secs(10);

/// Upper bound on cached handshake responses; the oldest is evicted first.
const HANDSHAKE_CACHE_LIMIT: usize = 64;

/// Upper bound on cached session responses.
const CACHE_LIMIT: usize = 256;

/// Minimum spacing of `PROBE` replies to one source.
const PROBE_SPACING: Duration = Duration::from_millis(100);

/// Upper bound on remembered probe sources.
const PROBE_SOURCES: usize = 64;

/// Attempt number of every response.
const RESPONSE_ATTEMPT: u8 = 1;

/// How long a camera may stay silent during capture before the AG32 leaves it
/// out and sets it up again.
const NO_FRAMES_DELAY: Duration = Duration::from_millis(500);

/// Camera fault codes `NOT_FOUND` and `NO_FRAMES` (`CONTROL_UART.md`).
const FAULT_NOT_FOUND: u8 = 1;
const FAULT_NO_FRAMES: u8 = 5;

/// Time from the `ACK` of a restarting action to the restart, as on the C5.
const RESTART_DELAY: Duration = Duration::from_millis(200);

/// A restart announced by its `ACK` and `CONNECTION_ENDING`, still to come.
struct PendingRestart {
    at: Instant,
    reason: &'static str,
    silence: Option<Duration>,
}

/// A `c5_nonce` this server issued.
struct Issued {
    nonce: Nonce,
    at: Instant,
}

/// A cached handshake response, keyed by the request's `pc_nonce`.
struct HandshakeCacheEntry {
    pc_nonce: Nonce,
    at: Instant,
    bytes: Vec<u8>,
}

/// A state-changing request waiting for the simulated AG32: `START_CAPTURE`,
/// `STOP_CAPTURE`, `RESTART_CAPTURE` or `DEVICE_ACTION` (`REBOOT_AG32`).
struct Pending {
    txid: u32,
    request: ControlType,
    due: Instant,
}

/// The one active PC connection.
struct Conn {
    id: u32,
    key: ConnKey,
    session_id: SessionId,
    endpoint: SocketAddr,
    data_addr: SocketAddr,

    /// Name the PC gave in its handshake. A later `IN_USE` reject quotes it,
    /// so the next PC learns who holds the device.
    pc_name: String,

    /// `data_flags` of the accepted handshake; fixed for the connection.
    data_flags: u8,

    /// Key of the encrypted records, when `data_flags` says so.
    data_key: Option<DataKey>,

    /// Last txid of `LOG` and `EVENT`; the next one is this plus one.
    unsolicited_txid: u32,
    replay: ReplayWindow,
    cache: HashMap<u32, (Instant, Vec<u8>)>,
    last_verified: Instant,
    pending: Option<Pending>,
}

/// Control-thread state.
pub(crate) struct Server {
    key: String,
    device_id: DeviceId,
    started: Instant,
    discovery_target: SocketAddr,
    discovery_interval: Duration,
    command_delay: Duration,
    idle_timeout: Duration,
    setup_silence: Duration,
    socket: UdpSocket,
    shared: Arc<Shared>,
    store: SessionStore,
    params: ParamStore,
    update: UpdateCtl,

    /// Random id of the simulated AG32 boot, changed by `REBOOT_AG32`.
    ag32_boot_id: u32,

    /// What the AG32 thinks of each camera.
    camera_states: [CameraState; 3],

    /// How long the AG32 tries to reconnect a camera before it faults it.
    reconnect_time: Duration,

    /// Whether `RECORD_NEXT_BOOT` armed a recording; the simulator keeps no
    /// stored logs, so this only shows in `DEVICE_INFO`.
    recording_armed: bool,

    /// While set and in the future, the simulator ignores all control
    /// traffic and sends no `DISCOVERY` (setup-mode boot).
    silent_until: Option<Instant>,

    /// Set from the `ACK` of a restarting action until the restart. The
    /// connection and its response cache stay, so a retransmitted request
    /// still gets its `ACK`; handshakes are dropped and the idle timeout waits.
    restart: Option<PendingRestart>,

    /// When each stored session last shook hands; loaded ones count from start.
    session_seen: Vec<(SessionId, Instant)>,

    /// Records sent when the current run started, for `STATUS` `forwarded`.
    run_baseline: u64,
    issued: VecDeque<Issued>,
    discovery_txid: u32,
    next_discovery: Instant,
    handshake_cache: Vec<HandshakeCacheEntry>,
    probe_seen: HashMap<SocketAddr, Instant>,
    conn: Option<Conn>,
    rng: StdRng,
}

/// What the simulated AG32 thinks of a camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CameraState {
    /// In capture; since when it has been silent, if it is.
    InUse { silent: Option<Instant> },

    /// Left out and being set up again since then.
    Reconnecting { since: Instant },

    /// Left out with this camera fault code. The AG32 goes on trying it.
    Faulted { code: u8 },
}

/// Next epoch: 1 after 0 and after 0xFFFF, never 0.
pub(crate) fn next_epoch(epoch: u16) -> u16 {
    epoch.checked_add(1).unwrap_or(1)
}

impl Server {
    /// Builds the server around an already bound socket.
    pub fn new(
        config: &SimConfig,
        socket: UdpSocket,
        shared: Arc<Shared>,
        store: SessionStore,
    ) -> Self {
        Self {
            key: config.key.clone(),
            device_id: config.device_id,
            started: Instant::now(),
            discovery_target: config.discovery_target,
            discovery_interval: Duration::from_millis(config.discovery_interval_ms),
            command_delay: Duration::from_millis(config.command_delay_ms),
            idle_timeout: Duration::from_millis(config.idle_timeout_ms),
            setup_silence: Duration::from_millis(config.setup_silence_ms),
            socket,
            shared,
            store,
            params: ParamStore::new(&config.name, config.data_encryption),
            update: UpdateCtl::new(
                config.update_outcome,
                Duration::from_millis(config.self_test_ms),
            ),
            ag32_boot_id: random_u32(),
            camera_states: [CameraState::InUse { silent: None }; 3],
            reconnect_time: Duration::from_millis(config.reconnect_ms),
            recording_armed: false,
            silent_until: None,
            restart: None,
            session_seen: Vec::new(),
            run_baseline: 0,
            issued: VecDeque::new(),
            discovery_txid: 0,
            next_discovery: Instant::now(),
            handshake_cache: Vec::new(),
            probe_seen: HashMap::new(),
            conn: None,
            // A fixed offset keeps this stream independent of the data thread's.
            rng: StdRng::seed_from_u64(config.seed ^ 0x5eed_c0de_0000_0001),
        }
    }

    /// Control thread body.
    pub fn run(mut self) {
        let mut buf = [0u8; RX_BUFFER];

        while !self.shared.shutdown.load(Ordering::Relaxed) {
            // Drain what is queued, then pause. On Windows, an ICMP port
            // unreachable for an earlier send surfaces as ConnectionReset;
            // it carries no information we need, so errors end the drain.
            while let Ok((len, src)) = self.socket.recv_from(&mut buf) {
                self.on_datagram(&buf[..len], src, Instant::now());
            }

            self.tick(Instant::now());
            thread::sleep(POLL);
        }
    }

    // -----------------------------------------------------------------
    // Timers

    /// Runs everything that depends on time.
    fn tick(&mut self, now: Instant) {
        self.finish_pending(now);
        self.check_cameras(now);
        self.update.tick(now);
        self.pump_update_progress();

        let events = std::mem::take(&mut *lock(&self.shared.events));
        for event in events {
            self.send_event(event);
        }

        let chunks = std::mem::take(&mut *lock(&self.shared.log_chunks));
        for chunk in chunks {
            self.send_unsolicited(|conn_id| S2C::LogData { conn_id, chunk });
        }

        if self.restart.as_ref().is_some_and(|r| now >= r.at)
            && let Some(restart) = self.restart.take()
        {
            self.restart_now(restart.reason, now, restart.silence);
        }

        // Liveness: any verified session packet refreshes the connection. A
        // pending restart ends it anyway.
        let idle = self.restart.is_none()
            && self
                .conn
                .as_ref()
                .is_some_and(|c| now.duration_since(c.last_verified) >= self.idle_timeout);
        if idle {
            self.end_connection(
                "idle timeout",
                now,
                Some((EndingReason::Idle, String::new())),
            );
        }

        // The setup-mode boot is over once its silence has passed.
        if self.silent_until.is_some_and(|until| now >= until) {
            self.silent_until = None;
        }

        // DISCOVERY_ENABLE 0 stops the broadcasts only; PROBE still works.
        let broadcasting = self.params.device_value(device_param::DISCOVERY_ENABLE) != 0;
        if self.conn.is_none()
            && broadcasting
            && self.silent_until.is_none()
            && now >= self.next_discovery
        {
            self.next_discovery = now + self.discovery_interval;
            self.send_discovery(self.discovery_target, false);
        }

        self.prune(now);
    }

    /// Drops expired nonces and cache entries.
    fn prune(&mut self, now: Instant) {
        self.issued
            .retain(|i| now.duration_since(i.at) <= NONCE_LIFETIME);
        self.handshake_cache
            .retain(|e| now.duration_since(e.at) <= CACHE_LIFETIME);
        self.probe_seen
            .retain(|_, at| now.duration_since(*at) <= PROBE_SPACING * 10);

        if let Some(conn) = &mut self.conn {
            conn.cache
                .retain(|_, (at, _)| now.duration_since(*at) <= CACHE_LIFETIME);
        }
    }

    // -----------------------------------------------------------------
    // Receiving

    /// Counts a datagram that produced no reply and no state change.
    fn drop_packet(&self) {
        self.shared.stat(|s| s.control_dropped += 1);
    }

    /// Validates (steps 1 to 4) and routes one datagram.
    fn on_datagram(&mut self, datagram: &[u8], src: SocketAddr, now: Instant) {
        // A device in its setup-mode boot hears nothing, like a silent one.
        let booting = self.silent_until.is_some_and(|until| now < until);
        if self.shared.faults().silent || booting {
            self.drop_packet();
            return;
        }

        let Ok(decoded) = decode_c2s(datagram) else {
            self.drop_packet();
            return;
        };

        match decoded.message {
            C2S::Probe { device_filter } => self.on_probe(device_filter, src, now),
            C2S::Handshake(request) => {
                self.on_handshake(datagram, src, decoded.header, request, now)
            }
            C2S::Session(request) => self.on_session(datagram, src, decoded.header, request, now),
        }
    }

    // -----------------------------------------------------------------
    // Discovery

    /// Sends a `DISCOVERY` with a fresh nonce to `dest`.
    fn send_discovery(&mut self, dest: SocketAddr, unicast_reply: bool) {
        let mut nonce = [0u8; 16];
        secure_fill(&mut nonce);
        let nonce = Nonce(nonce);

        // Only the last few nonces stay valid.
        self.issued.push_back(Issued {
            nonce,
            at: Instant::now(),
        });
        while self.issued.len() > NONCE_SLOTS {
            self.issued.pop_front();
        }

        // The txid is a free-running counter; zero is skipped.
        self.discovery_txid = self.discovery_txid.wrapping_add(1).max(1);

        let message = S2C::Discovery {
            device_id: self.device_id,
            nonce,
            active: self.conn.is_some(),
            name: self.params.name().to_owned(),
        };

        if let Ok(bytes) = encode_s2c(&message, RESPONSE_ATTEMPT, self.discovery_txid, Auth::None) {
            // A failed send is indistinguishable from a lost datagram.
            let _ = self.socket.send_to(&bytes, dest);
            self.shared.stat(|s| {
                s.discoveries_sent += 1;
                s.probes_answered += u64::from(unicast_reply);
            });
        }
    }

    /// Answers a matching `PROBE` with a unicast `DISCOVERY`, at most once per
    /// 100 ms per source.
    fn on_probe(&mut self, filter: DeviceId, src: SocketAddr, now: Instant) {
        let matches = filter == DeviceId::default() || filter == self.device_id;
        let limited = self
            .probe_seen
            .get(&src)
            .is_some_and(|at| now.duration_since(*at) < PROBE_SPACING);

        if !matches || limited {
            self.drop_packet();
            return;
        }

        // A flood of distinct sources must not grow the table without bound.
        if self.probe_seen.len() >= PROBE_SOURCES {
            self.probe_seen.clear();
        }
        self.probe_seen.insert(src, now);

        self.send_discovery(src, true);
    }

    // -----------------------------------------------------------------
    // Handshake

    /// Builds, caches and sends a handshake response.
    fn reply_handshake(
        &mut self,
        txid: u32,
        pc_nonce: Nonce,
        response: HandshakeResponse,
        auth_key: Option<&ConnKey>,
        dest: SocketAddr,
        now: Instant,
    ) {
        let auth = auth_key.map_or(Auth::Zero, Auth::Conn);
        let Ok(bytes) = encode_s2c(&S2C::Handshake(response), RESPONSE_ATTEMPT, txid, auth) else {
            return;
        };

        // Rejected handshakes are cached too, so a flood must not grow this.
        if self.handshake_cache.len() >= HANDSHAKE_CACHE_LIMIT {
            self.handshake_cache.remove(0);
        }
        self.handshake_cache.push(HandshakeCacheEntry {
            pc_nonce,
            at: now,
            bytes: bytes.clone(),
        });
        self.transmit(&bytes, dest);
    }

    /// Handles a `HANDSHAKE` request in the spec's check order.
    fn on_handshake(
        &mut self,
        datagram: &[u8],
        src: SocketAddr,
        header: Header,
        request: HandshakeRequest,
        now: Instant,
    ) {
        // The device is about to restart; the PC reconnects after it.
        if self.restart.is_some() {
            return;
        }

        // A retransmission with the same pc_nonce gets the cached response.
        if let Some(entry) = self
            .handshake_cache
            .iter()
            .find(|e| e.pc_nonce == request.pc_nonce)
        {
            let bytes = entry.bytes.clone();
            self.transmit(&bytes, src);
            return;
        }

        let reject = |server: &mut Self, reason: ReasonCode, text: &str| {
            server.shared.stat(|s| s.handshakes_rejected += 1);
            server
                .shared
                .log(&format!("handshake from {src} rejected: {text}"));

            let response = HandshakeResponse {
                accepted: false,
                reason,
                session_id: SessionId::default(),
                conn_id: 0,
                data_flags: 0,
                reason_text: text.to_owned(),
            };
            server.reply_handshake(header.txid, request.pc_nonce, response, None, src, now);
        };

        if request.device_id != self.device_id {
            return reject(self, ReasonCode::WrongDevice, "wrong device");
        }

        // The nonce is only checked here; it is consumed on success.
        let fresh = self
            .issued
            .iter()
            .any(|i| i.nonce == request.c5_nonce && now.duration_since(i.at) <= NONCE_LIFETIME);
        if !fresh {
            return reject(self, ReasonCode::StaleNonce, "stale nonce");
        }

        if request.mode == HandshakeMode::Session && !self.store.contains(&request.session_id) {
            return reject(self, ReasonCode::UnknownSession, "unknown session");
        }

        // Key mode signs with the device key, session mode with session_key.
        let session_key =
            derive_session_key(self.key.as_bytes(), &self.device_id, &request.session_id);
        let verified = match request.mode {
            HandshakeMode::Key => verify_handshake(datagram, self.key.as_bytes()),
            HandshakeMode::Session => verify_handshake(datagram, session_key.as_bytes()),
        };
        if !verified {
            return reject(self, ReasonCode::BadProof, "bad proof");
        }

        // The request is authentic, so a reject here still consumes the nonce;
        // a captured request cannot be replayed later.
        let ending = match self.in_use_decision(src, &request) {
            Ok(ending) => ending,
            Err((reason, text)) => {
                self.issued.retain(|i| i.nonce != request.c5_nonce);
                return reject(self, reason, &text);
            }
        };

        self.accept_handshake(src, header, request, now, ending);
    }

    /// Applies the in-use rules to a verified handshake while a connection is
    /// active. `Ok` carries the notice for the connection the handshake ends
    /// (none when nothing is ended, or when the old PC is told nothing);
    /// `Err` is the reject code and its text.
    fn in_use_decision(
        &self,
        src: SocketAddr,
        request: &HandshakeRequest,
    ) -> Result<Option<(EndingReason, String)>, (ReasonCode, String)> {
        let Some(conn) = &self.conn else {
            return Ok(None);
        };

        // The same PC reclaiming its connection, for example after a Wi-Fi
        // drop. From another endpoint it is a copy of the session, so the old
        // PC is told it was replaced and does not reclaim the device in turn.
        if request.mode == HandshakeMode::Session && request.session_id == conn.session_id {
            let notice = (src != conn.endpoint).then(|| (EndingReason::Replaced, String::new()));

            return Ok(notice);
        }

        // An update must finish before the device changes hands, so takeover
        // does not override it.
        if self.update.transfer_active() {
            return Err((ReasonCode::UpdateActive, "update in progress".to_owned()));
        }

        if !request.takeover {
            // The name lets the next PC say who holds the device.
            return Err((ReasonCode::InUse, conn.pc_name.clone()));
        }

        Ok(Some((EndingReason::TakenOver, request.pc_name.clone())))
    }

    /// Completes a verified handshake: takeover, session, keys, response.
    /// `ending` is the notice for the connection it replaces, from
    /// [`Self::in_use_decision`].
    fn accept_handshake(
        &mut self,
        src: SocketAddr,
        header: Header,
        request: HandshakeRequest,
        now: Instant,
        ending: Option<(EndingReason, String)>,
    ) {
        if self.conn.is_some() {
            self.end_connection("superseded by a new handshake", now, ending);
        }
        self.issued.retain(|i| i.nonce != request.c5_nonce);

        let (session_id, saved) = match request.mode {
            HandshakeMode::Key => self.store.issue(&request.pc_name),
            HandshakeMode::Session => (
                request.session_id,
                self.store.touch(&request.session_id, &request.pc_name),
            ),
        };

        // The session stays valid in memory; only persistence failed.
        if let Err(error) = saved {
            self.shared.stat(|s| s.store_write_errors += 1);
            self.shared
                .log(&format!("session store write failed: {error}"));
        }

        // `LIST_SESSIONS` reports the time since this handshake.
        self.session_seen.retain(|(id, _)| *id != session_id);
        self.session_seen.push((session_id, now));

        let session_key = derive_session_key(self.key.as_bytes(), &self.device_id, &session_id);
        let conn_key = derive_conn_key(&session_key, &request.c5_nonce, &request.pc_nonce);

        // Data encryption follows the policy in effect now; a later change of
        // the policy does not touch this connection.
        let encrypted = match self.params.device_value(device_param::DATA_ENCRYPTION) {
            0 => false,
            1 => request.encrypt_data,
            _ => true,
        };
        let data_flags = if encrypted { DATA_FLAG_ENCRYPTED } else { 0 };
        let data_key = encrypted.then(|| derive_data_key(&conn_key));

        // A zero conn_id means "none", so draw until it is nonzero.
        let conn_id = loop {
            let id = random_u32();
            if id != 0 {
                break id;
            }
        };

        self.conn = Some(Conn {
            id: conn_id,
            key: conn_key.clone(),
            session_id,
            endpoint: src,
            data_addr: SocketAddr::new(src.ip(), request.data_port),
            pc_name: request.pc_name.clone(),
            data_flags,
            data_key,
            unsolicited_txid: 0,
            replay: ReplayWindow::new(),
            cache: HashMap::new(),
            last_verified: now,
            pending: None,
        });
        self.shared.stat(|s| {
            s.connected = true;
            s.capture_state = CaptureState::Stopped;
            s.handshakes_accepted += 1;
        });
        self.shared.log(&format!(
            "connected: {src} ({}), data port {}, {}",
            request.pc_name,
            request.data_port,
            if encrypted { "encrypted" } else { "plaintext" }
        ));

        let response = HandshakeResponse {
            accepted: true,
            reason: ReasonCode::Ok,
            session_id,
            conn_id,
            data_flags,
            reason_text: "ok".to_owned(),
        };
        self.reply_handshake(
            header.txid,
            request.pc_nonce,
            response,
            Some(&conn_key),
            src,
            now,
        );
    }

    // -----------------------------------------------------------------
    // Session requests

    /// Validates (steps 5 and 6) and handles a session request.
    fn on_session(
        &mut self,
        datagram: &[u8],
        src: SocketAddr,
        header: Header,
        request: SessionRequest,
        now: Instant,
    ) {
        let Some(conn) = self.conn.as_mut() else {
            self.drop_packet();
            return;
        };

        // Step 5: endpoint, connection id and trailer.
        if src != conn.endpoint
            || request.conn_id != conn.id
            || !verify_message(datagram, &conn.key)
        {
            self.drop_packet();
            return;
        }
        conn.last_verified = now;

        // Step 6: transaction id window.
        match conn.replay.check(header.txid) {
            ReplayVerdict::New => self.handle_request(header.txid, request.kind, now),
            ReplayVerdict::Duplicate => {
                let cached = conn.cache.get(&header.txid).map(|(_, bytes)| bytes.clone());

                match cached {
                    Some(bytes) => self.transmit(&bytes, src),
                    // The answer is not ready (pending command) or was never cached.
                    None => self.drop_packet(),
                }
            }
            ReplayVerdict::Drop => self.drop_packet(),
        }
    }

    /// Encodes, caches and sends a session response to the PC endpoint.
    fn reply_session(&mut self, txid: u32, message: &S2C) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        let Some(bytes) = encode_reply(message, txid, conn.id, &conn.key) else {
            return;
        };

        if conn.cache.len() >= CACHE_LIMIT {
            conn.cache.clear();
        }
        conn.cache.insert(txid, (Instant::now(), bytes.clone()));

        let endpoint = conn.endpoint;
        self.transmit(&bytes, endpoint);
    }

    // -----------------------------------------------------------------
    // Unsolicited messages

    /// Sends one `LOG` or `EVENT`: next txid of the connection, flags 0,
    /// attempt 1, signed with the connection key, not cached.
    fn send_unsolicited(&mut self, build: impl FnOnce(u32) -> S2C) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };

        // The counter starts at 1 and skips 0 if it ever wraps.
        conn.unsolicited_txid = conn.unsolicited_txid.wrapping_add(1).max(1);
        let message = build(conn.id);

        let auth = Auth::Conn(&conn.key);
        let Ok(bytes) = encode_s2c(&message, RESPONSE_ATTEMPT, conn.unsolicited_txid, auth) else {
            return;
        };

        let endpoint = conn.endpoint;
        self.transmit(&bytes, endpoint);
    }

    /// Sends an `EVENT` to the connected PC.
    fn send_event(&mut self, event: Event) {
        self.send_unsolicited(|conn_id| S2C::Event { conn_id, event });
    }

    /// Sends a `LOG` line if its source is forwarded at this level.
    fn send_log(&mut self, source: LogSource, level: LogLevel, text: &str) {
        let (bit, level_param) = match source {
            LogSource::C5 => (0b01, device_param::LOG_LEVEL_C5),
            LogSource::Ag32 => (0b10, device_param::LOG_LEVEL_AG32),
        };

        let forwarded = self.params.device_value(device_param::LOG_FORWARD) & bit != 0;
        let kept = (level as i32) <= self.params.device_value(level_param);
        if !forwarded || !kept {
            return;
        }

        let uptime_ms = u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX);
        let text = truncate_text(text, MAX_LOG_LINE_BYTES);

        // A line longer than one body goes out in parts, as the C5 sends it.
        let parts: Vec<&[u8]> = text.as_bytes().chunks(MAX_LOG_PART_BYTES).collect();
        let parts = if parts.is_empty() {
            vec![&[][..]]
        } else {
            parts
        };
        let last = parts.len() - 1;

        for (index, part) in parts.iter().enumerate() {
            let flags = if index < last { LOG_PART_MORE } else { 0 };

            self.send_unsolicited(|conn_id| {
                S2C::Log(LogLine {
                    conn_id,
                    source,
                    level,
                    dropped: 0,
                    uptime_ms,
                    part: index as u8 | flags,
                    text: part.to_vec(),
                })
            });
        }
    }

    /// Announces a changed update status to the PC that started the update.
    fn pump_update_progress(&mut self) {
        let Some(conn_id) = self.conn.as_ref().map(|conn| conn.id) else {
            return;
        };

        if let Some(status) = self.update.take_progress(conn_id) {
            self.send_event(Event::UpdateProgress(status));
        }
    }

    /// Sends a response, unless the fault settings say to lose it.
    fn transmit(&mut self, bytes: &[u8], dest: SocketAddr) {
        let rate = self.shared.faults().drop_control_reply_rate;

        if chance(&mut self.rng, rate) {
            self.shared.stat(|s| s.replies_dropped += 1);
            return;
        }

        let _ = self.socket.send_to(bytes, dest);
    }

    // -----------------------------------------------------------------
    // Connection end

    /// Ends the connection: data stops, capture stops, keys and caches go, and
    /// broadcasting resumes at once. With `ending`, the PC first gets
    /// `CONNECTION_ENDING` with that reason and name, signed with the
    /// connection key. Without it the PC is not told, as after `DISCONNECT`,
    /// which the PC already knows about from its own `ACK`.
    fn end_connection(
        &mut self,
        reason: &str,
        now: Instant,
        ending: Option<(EndingReason, String)>,
    ) {
        if self.conn.is_none() {
            return;
        }

        // Sent before the connection goes, since the key and endpoint are its.
        if let Some((kind, pc_name)) = ending {
            self.send_event(Event::ConnectionEnding {
                reason: kind as u8,
                pc_name,
            });
        }
        self.conn = None;

        self.shared.set_run(None, None, [0.0; 3]);
        self.shared.stat(|s| {
            s.connected = false;
            s.capture_state = CaptureState::Stopped;
            s.connections_ended += 1;
        });
        self.shared.log(&format!("connection ended: {reason}"));

        self.handshake_cache.clear();
        self.next_discovery = now;
    }
}

/// A random `u32` from the OS-seeded CSPRNG.
fn random_u32() -> u32 {
    let mut raw = [0u8; 4];
    secure_fill(&mut raw);

    u32::from_le_bytes(raw)
}

/// Builds a `NACK` with the given reason and `detail` ([`NO_DETAIL`] when no
/// configure entry is meant).
fn nack(
    conn_id: u32,
    request_type: ControlType,
    reason: ReasonCode,
    detail: u8,
    text: &str,
) -> S2C {
    S2C::Nack {
        conn_id,
        request_type,
        reason,
        detail,
        reason_text: text.to_owned(),
    }
}

/// Encodes a session response. An `ACK` whose result does not fit a datagram
/// is replaced by `NACK FAILED`, so the PC never waits for a lost answer.
fn encode_reply(message: &S2C, txid: u32, conn_id: u32, key: &ConnKey) -> Option<Vec<u8>> {
    if let Ok(bytes) = encode_s2c(message, RESPONSE_ATTEMPT, txid, Auth::Conn(key)) {
        return Some(bytes);
    }

    let S2C::Ack { request_type, .. } = message else {
        return None;
    };
    let fallback = nack(
        conn_id,
        *request_type,
        ReasonCode::Failed,
        NO_DETAIL,
        "reply too large",
    );

    encode_s2c(&fallback, RESPONSE_ATTEMPT, txid, Auth::Conn(key)).ok()
}

/// `text` cut to at most `limit` bytes on a character boundary.
fn truncate_text(text: &str, limit: usize) -> String {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    text.get(..end).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Property: many distinct rejected handshakes never grow the handshake
    // cache beyond its limit, and the newest entries are kept.
    #[test]
    fn handshake_cache_is_bounded() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let config = SimConfig::default();
        let shared = Arc::new(Shared::new(
            config.faults,
            [crate::CameraBehavior::Working; 3],
            None,
        ));
        let store = SessionStore::open(None).unwrap();
        let mut server = Server::new(&config, socket, shared, store);

        let sink = UdpSocket::bind("127.0.0.1:0").unwrap();
        let src = sink.local_addr().unwrap();

        let mut last = Nonce::default();
        for i in 0..(HANDSHAKE_CACHE_LIMIT * 2) as u8 {
            // A wrong device id makes every request a cached rejection.
            last = Nonce([i.wrapping_add(1); 16]);
            let request = HandshakeRequest {
                mode: HandshakeMode::Key,
                device_id: DeviceId([0xEE; 8]),
                c5_nonce: Nonce([0; 16]),
                pc_nonce: last,
                session_id: SessionId::default(),
                data_port: 1,
                pc_name: String::new(),
                encrypt_data: false,
                takeover: false,
            };
            let bytes = protocol::encode_c2s(
                &C2S::Handshake(request),
                1,
                1,
                Auth::Handshake(b"irrelevant-key-0123456789"),
            )
            .unwrap();

            server.on_datagram(&bytes, src, Instant::now());
        }

        assert_eq!(server.handshake_cache.len(), HANDSHAKE_CACHE_LIMIT);
        assert!(server.handshake_cache.iter().any(|e| e.pc_nonce == last));
    }

    // Property: epochs count up from 1 and wrap 0xFFFF to 1, never to 0.
    #[test]
    fn epoch_wraps_past_zero() {
        assert_eq!(next_epoch(0), 1);
        assert_eq!(next_epoch(1), 2);
        assert_eq!(next_epoch(0xFFFE), 0xFFFF);
        assert_eq!(next_epoch(0xFFFF), 1);
    }

    // Property: log text is cut on a character boundary at the byte limit.
    #[test]
    fn log_text_is_cut_on_a_character_boundary() {
        assert_eq!(truncate_text("abc", 10), "abc");
        assert_eq!(truncate_text("abcdef", 4), "abcd");
        // The two-byte character does not fit in 2 bytes after "a".
        assert_eq!(truncate_text("a\u{e9}", 2), "a");
    }
}
