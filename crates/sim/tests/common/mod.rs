//! Minimal PC-side test client for the simulator: discovery, handshakes,
//! authenticated session requests and a data receiver.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use codec::{
    FRAME_PIXELS, Frame, PipelineConfig, PipelineEvent, ReceivePipeline, RestartReason, reconstruct,
};
use protocol::{
    Auth, C2S, ConfigEntry, ConfigOp, Configure, ConnKey, ControlType, DataKey, DeviceId, Event,
    HandshakeMode, HandshakeRequest, HandshakeResponse, Header, Nonce, ReasonCode, RequestKind,
    S2C, SessionId, SessionKey, SessionRequest, decode_s2c, decrypt_record, derive_conn_key,
    derive_data_key, derive_session_key, encode_c2s, verify_message,
};
use sim::{SimConfig, SimHandle, Simulator, synthetic_frame};

/// Generous wait for something that must happen.
pub const WAIT: Duration = Duration::from_secs(3);

/// Wait before concluding that something will not happen.
pub const QUIET: Duration = Duration::from_millis(300);

/// Longer than the 200 ms from the `ACK` of a restarting action to the
/// restart, during which the connection still stands.
pub const RESTART_WAIT: Duration = Duration::from_millis(300);

/// Counter that keeps temporary names and nonces unique inside the process.
static UNIQUE: AtomicU64 = AtomicU64::new(1);

/// 16 unique bytes (not secret; tests only need them to differ).
fn unique_bytes() -> [u8; 16] {
    let n = UNIQUE.fetch_add(1, Ordering::Relaxed);
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);

    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&n.to_le_bytes());
    out[8..].copy_from_slice(&t.to_le_bytes());
    out
}

/// A file path under the OS temp directory that is removed on drop.
pub struct TempFile(pub PathBuf);

impl TempFile {
    /// A unique path; the file is not created.
    pub fn new(tag: &str) -> Self {
        let name = format!(
            "lunatrack-sim-test-{tag}-{}-{}.json",
            std::process::id(),
            UNIQUE.fetch_add(1, Ordering::Relaxed)
        );

        Self(std::env::temp_dir().join(name))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);

        let mut temp = self.0.clone().into_os_string();
        temp.push(".tmp");
        let _ = std::fs::remove_file(PathBuf::from(temp));
    }
}

/// Binds a loopback UDP socket with a large receive buffer.
pub fn big_socket() -> UdpSocket {
    let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)
        .expect("create socket");
    socket
        .set_recv_buffer_size(8 * 1024 * 1024)
        .expect("set receive buffer");

    let addr: SocketAddr = (Ipv4Addr::LOCALHOST, 0).into();
    socket.bind(&addr.into()).expect("bind loopback");

    socket.into()
}

/// Receives one datagram, waiting up to `timeout`.
///
/// Windows reports ICMP port-unreachable as `ConnectionReset` on a later
/// receive; it is skipped.
pub fn recv_datagram(socket: &UdpSocket, timeout: Duration) -> Option<(Vec<u8>, SocketAddr)> {
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 2048];

    // Polling a non-blocking socket avoids SO_RCVTIMEO, which on Windows can
    // lose a datagram that arrives just as the timeout expires.
    socket.set_nonblocking(true).expect("set non-blocking");

    loop {
        match socket.recv_from(&mut buf) {
            Ok((len, src)) => return Some((buf[..len].to_vec(), src)),
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_micros(500));
            }
            Err(e) if e.kind() == ErrorKind::ConnectionReset => continue,
            Err(e) => panic!("receive failed: {e}"),
        }
    }
}

/// Discards everything queued on `socket`.
pub fn drain(socket: &UdpSocket) {
    while recv_datagram(socket, Duration::from_millis(2)).is_some() {}
}

/// A decoded `DISCOVERY`.
#[derive(Clone, Debug)]
pub struct Discovery {
    pub device_id: DeviceId,
    pub nonce: Nonce,
    pub active: bool,
    pub name: String,
    pub src: SocketAddr,
}

/// Receives one `DISCOVERY` on `socket`.
pub fn recv_discovery(socket: &UdpSocket, timeout: Duration) -> Option<Discovery> {
    let (bytes, src) = recv_datagram(socket, timeout)?;
    let decoded = decode_s2c(&bytes).expect("a valid datagram");

    match decoded.message {
        S2C::Discovery {
            device_id,
            nonce,
            active,
            name,
        } => Some(Discovery {
            device_id,
            nonce,
            active,
            name,
            src,
        }),
        other => panic!("expected DISCOVERY, got {other:?}"),
    }
}

/// A running simulator plus the socket that stands in for the PC discovery port.
pub struct Rig {
    pub sim: SimHandle,
    pub disc: UdpSocket,
    pub addr: SocketAddr,
}

impl Rig {
    /// Starts a simulator on loopback with fast discovery; `tweak` edits the config.
    pub fn start(tweak: impl FnOnce(&mut SimConfig)) -> Self {
        let disc = big_socket();
        let mut config = SimConfig {
            control_bind: (Ipv4Addr::LOCALHOST, 0).into(),
            discovery_target: disc.local_addr().expect("local addr"),
            discovery_interval_ms: 100,
            command_delay_ms: 20,
            fps: Some(20.0),
            ..SimConfig::default()
        };
        tweak(&mut config);

        let sim = Simulator::spawn(config).expect("spawn simulator");
        let addr = sim.control_addr();

        Self { sim, disc, addr }
    }

    /// The newest broadcast `DISCOVERY` (older queued ones are discarded).
    pub fn fresh_discovery(&self) -> Discovery {
        drain(&self.disc);
        recv_discovery(&self.disc, WAIT).expect("a DISCOVERY broadcast")
    }
}

/// Credential of a handshake request.
pub enum Mode<'a> {
    Key(&'a str),
    Session(&'a SessionKey),
}

/// Result of a handshake attempt.
pub struct Handshake {
    pub header: Header,
    pub response: HandshakeResponse,
    pub bytes: Vec<u8>,
}

/// Owned credential kept for retransmissions.
#[derive(Clone)]
enum Credential {
    Key(String),
    Session(SessionKey),
}

/// State of an established connection on the PC side.
pub struct PcConn {
    pub id: u32,
    pub key: ConnKey,
    pub next_txid: u32,
}

/// A minimal PC: one control socket, one data socket.
pub struct Pc {
    pub sock: UdpSocket,
    pub data: UdpSocket,
    pub sim: SocketAddr,
    pub conn: Option<PcConn>,
    pub session: Option<(SessionId, SessionKey)>,

    /// Whether the next handshake asks for encrypted data (`ENCRYPT_DATA`).
    pub ask_encryption: bool,

    /// Whether the next handshake sets `TAKEOVER`. Off by default, as a PC
    /// only takes a device over on the user's word.
    pub takeover: bool,

    /// Name sent in the handshake (`pc_name`).
    pub name: String,
    pending: Option<(HandshakeRequest, Credential)>,
}

impl Pc {
    pub fn new(sim: SocketAddr) -> Self {
        Self {
            sock: big_socket(),
            data: big_socket(),
            sim,
            conn: None,
            session: None,
            ask_encryption: false,
            takeover: false,
            name: "test-pc".to_owned(),
            pending: None,
        }
    }

    /// Sends a handshake to the simulator and returns its reply, if any.
    pub fn try_handshake(
        &mut self,
        mode: Mode<'_>,
        device_id: DeviceId,
        c5_nonce: Nonce,
        session_id: SessionId,
    ) -> Option<Handshake> {
        let request = HandshakeRequest {
            mode: match mode {
                Mode::Key(_) => HandshakeMode::Key,
                Mode::Session(_) => HandshakeMode::Session,
            },
            device_id,
            c5_nonce,
            pc_nonce: Nonce(unique_bytes()),
            session_id,
            data_port: self.data.local_addr().expect("local addr").port(),
            pc_name: self.name.clone(),
            encrypt_data: self.ask_encryption,
            takeover: self.takeover,
        };
        let credential = match mode {
            Mode::Key(key) => Credential::Key(key.to_owned()),
            Mode::Session(session_key) => Credential::Session(session_key.clone()),
        };

        self.pending = Some((request, credential));

        self.send_pending_handshake(1)
    }

    /// Resends the last handshake with `attempt` (same pc_nonce, new trailer).
    pub fn retransmit_handshake(&mut self, attempt: u8) -> Option<Handshake> {
        self.send_pending_handshake(attempt)
    }

    fn send_pending_handshake(&mut self, attempt: u8) -> Option<Handshake> {
        let (request, credential) = self.pending.clone().expect("a handshake was started");
        let secret: &[u8] = match &credential {
            Credential::Key(key) => key.as_bytes(),
            Credential::Session(session_key) => session_key.as_bytes(),
        };

        let bytes = encode_c2s(
            &C2S::Handshake(request.clone()),
            attempt,
            1,
            Auth::Handshake(secret),
        )
        .expect("encode handshake");
        self.sock.send_to(&bytes, self.sim).expect("send");

        let (reply, _) = recv_datagram(&self.sock, WAIT)?;
        let decoded = decode_s2c(&reply).expect("a valid response");
        let S2C::Handshake(response) = decoded.message else {
            panic!("expected a handshake response");
        };

        if response.accepted {
            let session_key = match &credential {
                Credential::Key(key) => {
                    derive_session_key(key.as_bytes(), &request.device_id, &response.session_id)
                }
                Credential::Session(session_key) => session_key.clone(),
            };
            let key = derive_conn_key(&session_key, &request.c5_nonce, &request.pc_nonce);
            assert!(verify_message(&reply, &key), "accepted trailer must verify");

            self.conn = Some(PcConn {
                id: response.conn_id,
                key,
                next_txid: 2,
            });
            self.session = Some((response.session_id, session_key));
        }

        Some(Handshake {
            header: decoded.header,
            response,
            bytes: reply,
        })
    }

    /// Like [`try_handshake`](Self::try_handshake) but a reply is required.
    pub fn handshake(
        &mut self,
        mode: Mode<'_>,
        device_id: DeviceId,
        c5_nonce: Nonce,
        session_id: SessionId,
    ) -> Handshake {
        self.try_handshake(mode, device_id, c5_nonce, session_id)
            .expect("a handshake reply")
    }

    /// Key-mode handshake answering `discovery`.
    pub fn pair(&mut self, key: &str, discovery: &Discovery) -> Handshake {
        self.handshake(
            Mode::Key(key),
            discovery.device_id,
            discovery.nonce,
            SessionId::default(),
        )
    }

    /// Sends a `PROBE` and returns the unicast `DISCOVERY` answer.
    pub fn probe(&self) -> Discovery {
        let probe = encode_c2s(
            &C2S::Probe {
                device_filter: DeviceId::default(),
            },
            1,
            1,
            Auth::None,
        )
        .expect("encode probe");
        self.sock.send_to(&probe, self.sim).expect("send");

        recv_discovery(&self.sock, WAIT).expect("unicast DISCOVERY")
    }

    /// Builds a signed session request with explicit txid and attempt.
    pub fn build_request(&self, txid: u32, attempt: u8, kind: RequestKind) -> Vec<u8> {
        let conn = self.conn.as_ref().expect("connected");

        encode_c2s(
            &C2S::Session(SessionRequest {
                conn_id: conn.id,
                kind,
            }),
            attempt,
            txid,
            Auth::Conn(&conn.key),
        )
        .expect("encode request")
    }

    /// Sends a request with the next txid and returns that txid.
    pub fn send_request(&mut self, kind: RequestKind) -> u32 {
        let conn = self.conn.as_mut().expect("connected");
        let txid = conn.next_txid;
        conn.next_txid += 1;

        let bytes = self.build_request(txid, 1, kind);
        self.sock.send_to(&bytes, self.sim).expect("send");

        txid
    }

    /// Receives one authenticated reply: header, message, raw bytes.
    pub fn recv_reply(&self, timeout: Duration) -> Option<(Header, S2C, Vec<u8>)> {
        let conn = self.conn.as_ref().expect("connected");
        let (bytes, src) = recv_datagram(&self.sock, timeout)?;

        assert_eq!(src, self.sim, "replies come from the control socket");
        assert!(verify_message(&bytes, &conn.key), "reply trailer verifies");
        let decoded = decode_s2c(&bytes).expect("a valid reply");

        Some((decoded.header, decoded.message, bytes))
    }

    /// Receives replies until one answers `txid`. `LOG` and `EVENT` messages
    /// have their own txid counter, so they are skipped here.
    pub fn await_reply(&self, txid: u32, timeout: Duration) -> Option<S2C> {
        let deadline = Instant::now() + timeout;

        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let (header, message, _) = self.recv_reply(left)?;
            let unsolicited = matches!(message, S2C::Log(_) | S2C::Event { .. });

            if header.txid == txid && !unsolicited {
                return Some(message);
            }
        }

        None
    }

    /// Receives messages until a `LOG` or `EVENT` arrives (replies are
    /// skipped) and returns its header and body.
    pub fn next_unsolicited(&self, timeout: Duration) -> Option<(Header, S2C)> {
        let deadline = Instant::now() + timeout;

        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let (header, message, _) = self.recv_reply(left)?;

            if matches!(message, S2C::Log(_) | S2C::Event { .. }) {
                return Some((header, message));
            }
        }

        None
    }

    /// Collects every `LOG` and `EVENT` that arrives within `window`.
    pub fn collect_unsolicited(&self, window: Duration) -> Vec<(Header, S2C)> {
        let deadline = Instant::now() + window;
        let mut out = Vec::new();

        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Some(item) = self.next_unsolicited(left) else {
                break;
            };
            out.push(item);
        }

        out
    }

    /// The `data_key` of the current connection.
    pub fn data_key(&self) -> DataKey {
        derive_data_key(&self.conn.as_ref().expect("connected").key)
    }

    /// Sends a configure request of the capture domain and returns the reply.
    pub fn configure_capture(&mut self, op: ConfigOp, entries: Vec<ConfigEntry>) -> S2C {
        self.call(RequestKind::ConfigureCapture(Configure { op, entries }))
    }

    /// Sends a configure request of the device domain and returns the reply.
    pub fn configure_device(&mut self, op: ConfigOp, entries: Vec<ConfigEntry>) -> S2C {
        self.call(RequestKind::ConfigureDevice(Configure { op, entries }))
    }

    /// Sends a request and waits for its reply.
    pub fn call(&mut self, kind: RequestKind) -> S2C {
        let txid = self.send_request(kind);

        self.await_reply(txid, WAIT).expect("a reply")
    }

    /// Asserts that nothing arrives on the control socket for [`QUIET`].
    pub fn expect_silence(&self) {
        if let Some((bytes, _)) = recv_datagram(&self.sock, QUIET) {
            panic!("unexpected datagram of {} bytes", bytes.len());
        }
    }
}

/// The result bytes of an `ACK` for `request`; panics on anything else.
pub fn ack_result(reply: S2C, request: ControlType) -> Vec<u8> {
    match reply {
        S2C::Ack {
            request_type,
            result,
            ..
        } if request_type == request => result,
        other => panic!("expected ACK for {request:?}, got {other:?}"),
    }
}

/// The decoded result of a successful configure request.
pub fn configure_result(reply: S2C, request: ControlType) -> Configure {
    Configure::decode(&ack_result(reply, request)).expect("a configure result")
}

/// Reason and `detail` of a `NACK`; panics on anything else.
pub fn nack_of(reply: S2C) -> (ReasonCode, u8) {
    match reply {
        S2C::Nack { reason, detail, .. } => (reason, detail),
        other => panic!("expected NACK, got {other:?}"),
    }
}

/// Numeric values of a configure result, in order (string entries skipped).
pub fn numeric_values(config: &Configure) -> Vec<i32> {
    config
        .entries
        .iter()
        .filter_map(|entry| match entry {
            ConfigEntry::Numeric { value, .. } => Some(*value),
            ConfigEntry::Text { .. } => None,
        })
        .collect()
}

/// The value of the numeric entry `(param, target)` of a configure result.
pub fn value_of(config: &Configure, param: u8, target: u8) -> i32 {
    config
        .entries
        .iter()
        .find_map(|entry| match entry {
            ConfigEntry::Numeric {
                param: p,
                target: t,
                value,
            } if *p == param && *t == target => Some(*value),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no entry {param:#04x}/{target:#04x} in {config:?}"))
}

/// A second PC that takes the connection over (it learns a nonce by probing,
/// because a connected simulator does not broadcast).
pub fn take_over(rig: &Rig) -> Pc {
    let mut pc = Pc::new(rig.addr);
    pc.takeover = true;
    let discovery = pc.probe();
    assert!(pc.pair(sim::DEFAULT_TEST_KEY, &discovery).response.accepted);

    pc
}

/// Waits for the next `DISCOVERY` broadcast and pairs a new PC (after a
/// restart or an idle timeout has ended the connection).
pub fn reconnect(rig: &Rig) -> Pc {
    let mut pc = Pc::new(rig.addr);
    let discovery = rig.fresh_discovery();
    assert!(pc.pair(sim::DEFAULT_TEST_KEY, &discovery).response.accepted);

    pc
}

/// Waits for the `CONNECTION_ENDING` notice on `pc`, skipping other
/// unsolicited messages. Returns its reason and `pc_name`.
pub fn next_ending(pc: &Pc, timeout: Duration) -> Option<(u8, String)> {
    let deadline = Instant::now() + timeout;

    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let (_, message) = pc.next_unsolicited(left)?;

        if let S2C::Event {
            event: Event::ConnectionEnding { reason, pc_name },
            ..
        } = message
        {
            return Some((reason, pc_name));
        }
    }

    None
}

/// Starts a rig, pairs a PC and returns both.
pub fn connected(tweak: impl FnOnce(&mut SimConfig)) -> (Rig, Pc) {
    connected_asking(tweak, false)
}

/// Like [`connected`], with the PC asking for encrypted data when `encrypt`.
pub fn connected_asking(tweak: impl FnOnce(&mut SimConfig), encrypt: bool) -> (Rig, Pc) {
    let rig = Rig::start(tweak);
    let mut pc = Pc::new(rig.addr);
    pc.ask_encryption = encrypt;

    let discovery = rig.fresh_discovery();
    let key = sim::DEFAULT_TEST_KEY;
    let reply = pc.pair(key, &discovery);
    assert!(reply.response.accepted, "pairing must succeed");

    (rig, pc)
}

/// Reconstruction a lossless transport must deliver for a synthetic frame.
pub fn expected_frame(stream: u8, index: u64) -> Box<[u8; FRAME_PIXELS]> {
    reconstruct(&synthetic_frame(stream, index))
}

/// Receives data records into a `ReceivePipeline` and collects its output.
pub struct DataRx {
    pub pipeline: ReceivePipeline,
    pub frames: [Vec<Frame>; 3],
    pub discard_events: u64,
    pub frames_discarded: u64,
    pub chunk_losses: u64,
    pub bad_datagrams: u64,
    pub restarts: Vec<RestartReason>,

    /// Key to decrypt records of an encrypted connection with.
    pub key: Option<DataKey>,
    origin: Instant,
}

impl DataRx {
    pub fn new() -> Self {
        Self {
            pipeline: ReceivePipeline::new(PipelineConfig::default()),
            frames: [Vec::new(), Vec::new(), Vec::new()],
            discard_events: 0,
            frames_discarded: 0,
            chunk_losses: 0,
            bad_datagrams: 0,
            restarts: Vec::new(),
            key: None,
            origin: Instant::now(),
        }
    }

    fn now_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    /// `EPOCH_STARTED` seen: accepts `epoch` and forgets earlier frames.
    pub fn start_epoch(&mut self, epoch: u16) {
        let now = self.now_ms();
        self.pipeline.start_epoch(epoch, now);
        self.frames.iter_mut().for_each(Vec::clear);
    }

    /// Feeds datagrams from `socket` until `done` or `limit` elapses, or the
    /// loss monitor asks for a restart.
    pub fn pump(&mut self, socket: &UdpSocket, limit: Duration, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + limit;
        let mut events = Vec::new();

        while Instant::now() < deadline && !done(self) {
            let now = self.now_ms();

            if let Some((mut datagram, _)) = recv_datagram(socket, Duration::from_millis(5)) {
                // An encrypted connection delivers ciphertext; a record that
                // does not decrypt cleanly counts as bad.
                let decrypted = self
                    .key
                    .as_ref()
                    .is_none_or(|key| decrypt_record(&mut datagram, key).is_ok());

                if !decrypted
                    || self
                        .pipeline
                        .push_datagram(&datagram, self.now_ms(), &mut events)
                        .is_err()
                {
                    self.bad_datagrams += 1;
                }
            }

            let restart = self.pipeline.poll(self.now_ms().max(now), &mut events);
            self.absorb(&mut events);

            if let Some(reason) = restart {
                self.restarts.push(reason);
                break;
            }
        }
    }

    fn absorb(&mut self, events: &mut Vec<PipelineEvent>) {
        for event in events.drain(..) {
            match event {
                PipelineEvent::Frame { stream, frame } => {
                    self.frames[usize::from(stream)].push(frame);
                }
                PipelineEvent::FrameDiscarded { frames, .. } => {
                    self.discard_events += 1;
                    self.frames_discarded += u64::from(frames);
                }
                PipelineEvent::ChunksLost { .. } => self.chunk_losses += 1,
            }
        }
    }

    /// True once every stream has at least `count` frames.
    pub fn have_frames(&self, count: usize) -> bool {
        self.frames.iter().all(|f| f.len() >= count)
    }
}

/// Classifies decoded frames of one stream against the synthetic content.
///
/// Frames arrive in order, so each one is searched for among the next
/// `window` expected indices after the previous match. Returns the number of
/// frames that matched and the number that match no expected frame.
pub fn classify(stream: u8, frames: &[Frame], window: u64) -> (usize, usize) {
    let mut cache: HashMap<u64, Box<[u8; FRAME_PIXELS]>> = HashMap::new();
    let (mut matched, mut wrong) = (0, 0);
    let mut next = 0u64;

    for frame in frames {
        let hit = (next..next + window).find(|&index| {
            let expected = cache
                .entry(index)
                .or_insert_with(|| expected_frame(stream, index));
            *expected == frame.pixels
        });

        match hit {
            Some(index) => {
                matched += 1;
                next = index + 1;
            }
            None => wrong += 1,
        }
    }

    (matched, wrong)
}
