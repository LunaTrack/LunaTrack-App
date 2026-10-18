//! Control thread: the server side of `CONTROL_UDP.md` (discovery, handshake,
//! session requests, liveness).
//!
//! Decisions that the spec leaves open:
//!
//! - `STATUS` answers `ACK` with five sim-specific result bytes:
//!   `capture_state` (u8), `capture_epoch` (u16, little-endian), the number of
//!   cameras (u8, always 3) and the frame rate rounded to an integer (u8,
//!   saturating).
//! - `START_CAPTURE` while capture is running behaves like `RESTART_CAPTURE`
//!   (a new epoch).
//! - While a state change is pending the capture state reads `STARTING` or
//!   `STOPPING` and no data is sent.
//! - Every response carries attempt 1. A duplicate request is answered with
//!   the cached bytes, so the replay is byte-identical.

use std::collections::{HashMap, VecDeque};
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use protocol::{
    Auth, C2S, CaptureState, ConnKey, ControlType, DeviceId, HandshakeMode, HandshakeRequest,
    HandshakeResponse, Header, Nonce, ReasonCode, ReplayVerdict, ReplayWindow, RequestKind, S2C,
    SessionId, SessionRequest, decode_c2s, derive_conn_key, derive_session_key, encode_s2c,
    verify_handshake, verify_message,
};
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::config::{SimConfig, chance, secure_fill};
use crate::shared::{Shared, lock};
use crate::store::SessionStore;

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

/// A state-changing request waiting for the simulated AG32.
struct Pending {
    txid: u32,
    request: ControlType,
    due: Instant,
}

/// The one active PC connection.
struct Conn {
    id: u32,
    key: ConnKey,
    endpoint: SocketAddr,
    data_addr: SocketAddr,
    replay: ReplayWindow,
    cache: HashMap<u32, (Instant, Vec<u8>)>,
    last_verified: Instant,
    pending: Option<Pending>,
}

/// Control-thread state.
pub(crate) struct Server {
    key: String,
    device_id: DeviceId,
    name: String,
    discovery_target: SocketAddr,
    discovery_interval: Duration,
    command_delay: Duration,
    idle_timeout: Duration,
    fps: u8,
    socket: UdpSocket,
    shared: Arc<Shared>,
    store: SessionStore,
    issued: VecDeque<Issued>,
    discovery_txid: u32,
    next_discovery: Instant,
    handshake_cache: Vec<HandshakeCacheEntry>,
    probe_seen: HashMap<SocketAddr, Instant>,
    conn: Option<Conn>,
    rng: StdRng,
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
            name: config.name.clone(),
            discovery_target: config.discovery_target,
            discovery_interval: Duration::from_millis(config.discovery_interval_ms),
            command_delay: Duration::from_millis(config.command_delay_ms),
            idle_timeout: Duration::from_millis(config.idle_timeout_ms),
            fps: config.fps.round().clamp(0.0, 255.0) as u8,
            socket,
            shared,
            store,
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

        // Liveness: any verified session packet refreshes the connection.
        let idle = self
            .conn
            .as_ref()
            .is_some_and(|c| now.duration_since(c.last_verified) >= self.idle_timeout);
        if idle {
            self.end_connection("idle timeout", now);
        }

        if self.conn.is_none() && now >= self.next_discovery {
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
        if self.shared.faults().silent {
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
            name: self.name.clone(),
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

        self.accept_handshake(src, header, request, now);
    }

    /// Completes a verified handshake: takeover, session, keys, response.
    fn accept_handshake(
        &mut self,
        src: SocketAddr,
        header: Header,
        request: HandshakeRequest,
        now: Instant,
    ) {
        // A valid handshake from any PC ends the previous connection.
        if self.conn.is_some() {
            self.end_connection("takeover", now);
        }
        self.issued.retain(|i| i.nonce != request.c5_nonce);

        let (session_id, saved) = match request.mode {
            HandshakeMode::Key => self.store.issue(),
            HandshakeMode::Session => (request.session_id, self.store.touch(&request.session_id)),
        };

        // The session stays valid in memory; only persistence failed.
        if let Err(error) = saved {
            self.shared.stat(|s| s.store_write_errors += 1);
            self.shared
                .log(&format!("session store write failed: {error}"));
        }

        let session_key = derive_session_key(self.key.as_bytes(), &self.device_id, &session_id);
        let conn_key = derive_conn_key(&session_key, &request.c5_nonce, &request.pc_nonce);

        // A zero conn_id means "none", so draw until it is nonzero.
        let conn_id = loop {
            let mut raw = [0u8; 4];
            secure_fill(&mut raw);
            let id = u32::from_le_bytes(raw);
            if id != 0 {
                break id;
            }
        };

        self.conn = Some(Conn {
            id: conn_id,
            key: conn_key.clone(),
            endpoint: src,
            data_addr: SocketAddr::new(src.ip(), request.data_port),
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
            "connected: {src} ({}), data port {}",
            request.pc_name, request.data_port
        ));

        let response = HandshakeResponse {
            accepted: true,
            reason: ReasonCode::Ok,
            session_id,
            conn_id,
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

    /// Executes a new, verified request.
    fn handle_request(&mut self, txid: u32, kind: RequestKind, now: Instant) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        let conn_id = conn.id;
        let busy = conn.pending.is_some();
        self.shared.stat(|s| s.requests_handled += 1);

        let (capture_state, epoch) = {
            let stats = lock(&self.shared.stats);
            (stats.capture_state, stats.epoch)
        };

        let nack = |request_type, reason, text: &str| S2C::Nack {
            conn_id,
            request_type,
            reason,
            reason_text: text.to_owned(),
        };

        let reply = match kind {
            RequestKind::Ping => Some(S2C::Pong {
                conn_id,
                capture_state,
                epoch,
            }),
            RequestKind::Status => {
                let [epoch_lo, epoch_hi] = epoch.to_le_bytes();

                Some(S2C::Ack {
                    conn_id,
                    request_type: ControlType::Status,
                    result: vec![capture_state as u8, epoch_lo, epoch_hi, 3, self.fps],
                })
            }
            RequestKind::Configure(_) => Some(nack(
                ControlType::ConfigureCapture,
                ReasonCode::Unsupported,
                "configure not supported",
            )),
            RequestKind::Start => self.begin_change(txid, ControlType::StartCapture, busy, now),
            RequestKind::Stop => self.begin_change(txid, ControlType::StopCapture, busy, now),
            RequestKind::Restart => self.begin_change(txid, ControlType::RestartCapture, busy, now),
        };

        if let Some(message) = reply {
            self.reply_session(txid, &message);
        }
    }

    /// Starts a state change, or returns the `BUSY` refusal.
    fn begin_change(
        &mut self,
        txid: u32,
        request: ControlType,
        busy: bool,
        now: Instant,
    ) -> Option<S2C> {
        let conn = self.conn.as_mut()?;

        if busy {
            return Some(S2C::Nack {
                conn_id: conn.id,
                request_type: request,
                reason: ReasonCode::Busy,
                reason_text: "another change is pending".to_owned(),
            });
        }

        conn.pending = Some(Pending {
            txid,
            request,
            due: now + self.command_delay,
        });

        // Forwarding stops while the "AG32" works.
        let state = if request == ControlType::StopCapture {
            CaptureState::Stopping
        } else {
            CaptureState::Starting
        };
        self.shared.stat(|s| s.capture_state = state);
        self.shared.set_run(None);

        None
    }

    /// Completes a pending state change once its delay has elapsed.
    fn finish_pending(&mut self, now: Instant) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        if !conn.pending.as_ref().is_some_and(|p| p.due <= now) {
            return;
        }
        let Some(pending) = conn.pending.take() else {
            return;
        };
        let (conn_id, data_addr) = (conn.id, conn.data_addr);

        let message = if pending.request == ControlType::StopCapture {
            self.shared
                .stat(|s| s.capture_state = CaptureState::Stopped);
            self.shared.log("capture stopped");

            S2C::Ack {
                conn_id,
                request_type: ControlType::StopCapture,
                result: Vec::new(),
            }
        } else {
            let mut epoch = 0;
            self.shared.stat(|s| {
                s.epoch = next_epoch(s.epoch);
                s.capture_state = CaptureState::Running;
                epoch = s.epoch;
            });
            self.shared.set_run(Some((epoch, data_addr)));
            self.shared.log(&format!("capture started, epoch {epoch}"));

            S2C::EpochStarted {
                conn_id,
                request_type: pending.request,
                epoch,
            }
        };

        self.reply_session(pending.txid, &message);
    }

    /// Encodes, caches and sends a session response to the PC endpoint.
    fn reply_session(&mut self, txid: u32, message: &S2C) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        let Ok(bytes) = encode_s2c(message, RESPONSE_ATTEMPT, txid, Auth::Conn(&conn.key)) else {
            return;
        };

        if conn.cache.len() >= CACHE_LIMIT {
            conn.cache.clear();
        }
        conn.cache.insert(txid, (Instant::now(), bytes.clone()));

        let endpoint = conn.endpoint;
        self.transmit(&bytes, endpoint);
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
    /// broadcasting resumes at once. The ended PC is not notified.
    fn end_connection(&mut self, reason: &str, now: Instant) {
        if self.conn.take().is_none() {
            return;
        }

        self.shared.set_run(None);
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

#[cfg(test)]
mod tests {
    use super::*;

    // Property: many distinct rejected handshakes never grow the handshake
    // cache beyond its limit, and the newest entries are kept.
    #[test]
    fn handshake_cache_is_bounded() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let config = SimConfig::default();
        let shared = Arc::new(Shared::new(config.faults, None));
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
}
