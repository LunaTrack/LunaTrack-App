//! The control client: handshakes and authenticated session requests over one
//! UDP socket.
//!
//! Every session packet of a connection leaves through this socket, because
//! its address becomes the PC control endpoint at the handshake. A single
//! reader task receives everything and routes it:
//!
//! - handshake responses go to the handshake in progress;
//! - session responses are checked (source, `conn_id`, trailer) and handed to
//!   the request waiting for that txid. A copy of an answered request finds no
//!   waiter and is ignored;
//! - unsolicited `LOG` and `EVENT` datagrams get the same checks plus the
//!   rule that their txid grows, and go to the session layer. They are never
//!   answered.
//!
//! Requests carry strictly increasing txids and are retransmitted on the
//! configured schedule with the same txid. State-changing requests are
//! serialized through one lock, so the client never trips the C5's `BUSY`.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use protocol::{
    Auth, C2S, CaptureState, ConnKey, ControlType, DATA_FLAG_ENCRYPTED, DataKey, DeviceId, Event,
    HandshakeMode, HandshakeRequest, LogChunk, LogLine, MAX_NAME_BYTES, Nonce, ReasonCode,
    RequestKind, S2C, SessionId, SessionKey, SessionRequest, decode_s2c, derive_conn_key,
    derive_data_key, derive_session_key, encode_c2s, verify_message,
};
use tokio::net::UdpSocket;
use tokio::sync::{MutexGuard, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::error::ClientError;
use crate::packets;
use crate::util::{MAX_DATAGRAM_BYTES, Shutdown, lock, random_bytes, truncate_utf8};

/// The txid of a handshake; session requests continue from 2.
const HANDSHAKE_TXID: u32 = 1;

/// How long a refused plaintext connection waits for the `ACK` of its `DISCONNECT`.
const REFUSED_DISCONNECT_WAIT: Duration = Duration::from_millis(300);

/// What proves the PC's identity in a handshake.
#[derive(Clone)]
pub enum Credential {
    /// The device key, for pairing (key mode).
    Key(String),

    /// A stored session, for reconnecting (session mode).
    Session {
        /// Session id issued at pairing.
        id: SessionId,
        /// Key derived at pairing.
        key: SessionKey,
    },
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Secrets never reach logs.
        match self {
            Self::Key(_) => f.write_str("Credential::Key(..)"),
            Self::Session { id, .. } => write!(f, "Credential::Session({id:?}, ..)"),
        }
    }
}

/// Everything a handshake needs.
#[derive(Debug)]
pub struct HandshakeParams {
    /// C5 control endpoint (the source of its `DISCOVERY`).
    pub server: SocketAddr,

    /// Device being connected to.
    pub device_id: DeviceId,

    /// Nonce of a recent `DISCOVERY` of that device.
    pub c5_nonce: Nonce,

    /// Key or session proof.
    pub credential: Credential,

    /// UDP port the data records should be sent to.
    pub data_port: u16,

    /// Name shown by the C5 (truncated to 32 bytes).
    pub pc_name: String,

    /// Asks the C5 for encrypted data records (the `ENCRYPT_DATA` flag).
    pub encrypt_data: bool,

    /// Ends another PC's connection (the `TAKEOVER` flag). Only ever set on
    /// the user's explicit request.
    pub takeover: bool,
}

/// An accepted handshake.
pub struct Established {
    /// The new connection, already installed in the client.
    pub connection: Arc<Connection>,

    /// Session id: new in key mode, unchanged in session mode.
    pub session_id: SessionId,

    /// Session key: derived in key mode, unchanged in session mode.
    pub session_key: SessionKey,
}

/// An established connection: id, key and txid counter.
pub struct Connection {
    server: SocketAddr,
    device_id: DeviceId,
    conn_id: u32,
    key: ConnKey,
    next_txid: AtomicU32,

    /// Whether the data records of this connection are encrypted.
    encrypted: bool,

    /// Highest txid accepted from an unsolicited `LOG` or `EVENT`; the C5
    /// counts these from 1 per connection, independent of our txids.
    last_unsolicited: AtomicU32,
}

impl Connection {
    /// The C5 control endpoint.
    pub fn server(&self) -> SocketAddr {
        self.server
    }

    /// The device at the other end.
    pub fn device_id(&self) -> DeviceId {
        self.device_id
    }

    /// The connection id chosen by the C5.
    pub fn conn_id(&self) -> u32 {
        self.conn_id
    }

    /// Whether the C5 encrypts the data records of this connection.
    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    /// The key of this connection's encrypted data records, if it has any.
    pub(crate) fn data_key(&self) -> Option<DataKey> {
        self.encrypted.then(|| derive_data_key(&self.key))
    }

    /// The next txid; strictly increasing, starting at 2.
    fn take_txid(&self) -> u32 {
        self.next_txid.fetch_add(1, Ordering::Relaxed)
    }

    /// Whether an unsolicited message with `txid` is new: strictly greater than
    /// every txid accepted before. Accepting records it.
    ///
    /// Call it only for a datagram whose trailer verified, or a forgery could
    /// burn the counter.
    fn accept_unsolicited(&self, txid: u32) -> bool {
        // `fetch_max` returns the previous maximum, so the txid is new exactly
        // when it exceeded it.
        self.last_unsolicited.fetch_max(txid, Ordering::Relaxed) < txid
    }
}

/// Outcome of one session request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestResult {
    /// `PONG` for a `PING`.
    Pong {
        /// Capture state of the C5.
        capture_state: CaptureState,
        /// Capture epoch of the C5.
        epoch: u16,
    },

    /// `ACK` with its result bytes; only the request tells which layout the
    /// caller decodes (see the typed results in `protocol`).
    Ack(Vec<u8>),

    /// `EPOCH_STARTED` with the new epoch.
    EpochStarted(u16),

    /// The C5 refused the request.
    Nack {
        /// Reason code.
        reason: ReasonCode,
        /// Index of the offending configure entry, otherwise `0xFF`.
        detail: u8,
        /// Reason text.
        text: String,
    },

    /// Every transmission went unanswered.
    Timeout,

    /// The connection was closed or replaced while waiting.
    Disconnected,
}

/// Proof that the caller holds the state-changing lock.
pub type StateGuard<'a> = MutexGuard<'a, ()>;

/// A request waiting for its response.
struct Pending {
    expect: ControlType,
    tx: oneshot::Sender<RequestResult>,
}

/// Channel that carries handshake responses (source, datagram) to the handshake.
type HandshakeSink = mpsc::UnboundedSender<(SocketAddr, Vec<u8>)>;

/// An authentic unsolicited message of the current connection.
#[derive(Debug)]
pub(crate) enum Unsolicited {
    /// A `LOG` line of the C5 or the AG32.
    Log(LogLine),

    /// An `EVENT`.
    Event {
        /// Connection the event belongs to (the current one).
        conn_id: u32,
        /// The event.
        event: Event,
    },

    /// A `LOG_DATA` chunk of a stored log the C5 pushes.
    LogData {
        /// Connection the chunk belongs to (the current one).
        conn_id: u32,
        /// The chunk.
        chunk: LogChunk,
    },
}

/// State shared with the reader task.
struct Shared {
    conn: RwLock<Option<Arc<Connection>>>,
    pending: Mutex<HashMap<u32, Pending>>,
    handshake: Mutex<Option<HandshakeSink>>,

    /// Where verified `LOG` and `EVENT` messages go.
    unsolicited: mpsc::UnboundedSender<Unsolicited>,
}

impl Shared {
    /// Routes one received datagram.
    fn dispatch(&self, datagram: &[u8], src: SocketAddr) {
        let decoded = match decode_s2c(datagram) {
            Ok(decoded) => decoded,
            Err(error) => {
                packets::dropped_with(src, datagram.len(), "decode error", error);

                return;
            }
        };
        packets::received(src, &decoded, datagram.len());

        let (conn_id, expect, result) = match decoded.message {
            // Handshake responses are verified by the handshake itself.
            S2C::Handshake(_) => {
                if let Some(tx) = lock(&self.handshake).as_ref() {
                    // The handshake may have just ended; a lost copy is harmless.
                    let _ = tx.send((src, datagram.to_vec()));
                } else {
                    packets::dropped(src, datagram.len(), "no handshake in progress");
                }

                return;
            }

            // DISCOVERY belongs to the discovery socket.
            S2C::Discovery { .. } => {
                packets::dropped(src, datagram.len(), "DISCOVERY on the control socket");

                return;
            }

            S2C::Pong {
                conn_id,
                capture_state,
                epoch,
            } => (
                conn_id,
                ControlType::Ping,
                RequestResult::Pong {
                    capture_state,
                    epoch,
                },
            ),
            S2C::Ack {
                conn_id,
                request_type,
                result,
            } => (conn_id, request_type, RequestResult::Ack(result)),
            S2C::EpochStarted {
                conn_id,
                request_type,
                epoch,
            } => (conn_id, request_type, RequestResult::EpochStarted(epoch)),
            S2C::Nack {
                conn_id,
                request_type,
                reason,
                detail,
                reason_text,
            } => (
                conn_id,
                request_type,
                RequestResult::Nack {
                    reason,
                    detail,
                    text: reason_text,
                },
            ),

            // Unsolicited: no request waits for them, and they are never answered.
            S2C::Log(line) => {
                let conn_id = line.conn_id;
                self.dispatch_unsolicited(
                    src,
                    datagram,
                    decoded.header.txid,
                    conn_id,
                    Unsolicited::Log(line),
                );

                return;
            }
            S2C::Event { conn_id, event } => {
                self.dispatch_unsolicited(
                    src,
                    datagram,
                    decoded.header.txid,
                    conn_id,
                    Unsolicited::Event { conn_id, event },
                );

                return;
            }
            S2C::LogData { conn_id, chunk } => {
                self.dispatch_unsolicited(
                    src,
                    datagram,
                    decoded.header.txid,
                    conn_id,
                    Unsolicited::LogData { conn_id, chunk },
                );

                return;
            }
        };

        // Spec validation step 5: right endpoint, right connection, valid tag.
        let Some(conn) = self.current() else {
            packets::dropped(src, datagram.len(), "no connection");

            return;
        };
        if src != conn.server {
            packets::dropped_with(
                src,
                datagram.len(),
                "foreign source",
                format_args!("connection is with {}", conn.server),
            );

            return;
        }
        if conn_id != conn.conn_id {
            packets::dropped_with(
                src,
                datagram.len(),
                "wrong conn_id",
                format_args!("got {conn_id:#010x}, expected {:#010x}", conn.conn_id),
            );

            return;
        }
        if !verify_message(datagram, &conn.key) {
            packets::dropped(src, datagram.len(), "trailer verification failed");

            return;
        }

        // Only the first authentic answer to an outstanding txid counts.
        let txid = decoded.header.txid;
        let mut pending = lock(&self.pending);
        if pending.get(&txid).is_some_and(|p| p.expect == expect)
            && let Some(waiter) = pending.remove(&txid)
        {
            let _ = waiter.tx.send(result);
        } else {
            packets::dropped_with(
                src,
                datagram.len(),
                "unexpected or duplicate txid",
                format_args!("txid {txid}"),
            );
        }
    }

    /// Hands an unsolicited `LOG` or `EVENT` to the session layer if it is
    /// authentic and new.
    ///
    /// The checks are those of a response (endpoint, connection, trailer) plus
    /// the replay rule: the txid must exceed every accepted one, so a replayed
    /// or reordered copy is dropped.
    fn dispatch_unsolicited(
        &self,
        src: SocketAddr,
        datagram: &[u8],
        txid: u32,
        conn_id: u32,
        message: Unsolicited,
    ) {
        let Some(conn) = self.current() else {
            packets::dropped(src, datagram.len(), "no connection");

            return;
        };
        if src != conn.server {
            packets::dropped_with(
                src,
                datagram.len(),
                "foreign source",
                format_args!("connection is with {}", conn.server),
            );

            return;
        }
        if conn_id != conn.conn_id {
            packets::dropped_with(
                src,
                datagram.len(),
                "wrong conn_id",
                format_args!("got {conn_id:#010x}, expected {:#010x}", conn.conn_id),
            );

            return;
        }
        if !verify_message(datagram, &conn.key) {
            packets::dropped(src, datagram.len(), "trailer verification failed");

            return;
        }

        // Only an authentic datagram may advance the counter.
        if !conn.accept_unsolicited(txid) {
            packets::dropped_with(
                src,
                datagram.len(),
                "unsolicited txid not newer",
                format_args!("txid {txid}"),
            );

            return;
        }

        // A closed channel means the client is shutting down.
        let _ = self.unsolicited.send(message);
    }

    /// The current connection, if any.
    fn current(&self) -> Option<Arc<Connection>> {
        self.conn.read().ok().and_then(|c| c.clone())
    }

    /// Replaces the connection and fails every request of the old one.
    fn install(&self, conn: Option<Arc<Connection>>) {
        if let Ok(mut slot) = self.conn.write() {
            *slot = conn;
        }

        // Dropping the waiters makes their requests report `Disconnected`.
        lock(&self.pending).clear();
    }
}

/// The control socket and the connection on it.
pub struct ControlClient {
    socket: Arc<UdpSocket>,
    local_addr: SocketAddr,
    shared: Arc<Shared>,
    schedule: Vec<Duration>,
    state_lock: tokio::sync::Mutex<()>,
    handshake_lock: tokio::sync::Mutex<()>,
}

impl ControlClient {
    /// Binds the control socket and starts the reader task.
    ///
    /// `retransmit_ms` is the wait after each transmission (see
    /// [`Timing::retransmit_ms`](crate::Timing)); it must not be empty.
    /// Verified `LOG` and `EVENT` messages arrive on `unsolicited`.
    pub(crate) async fn start(
        bind: SocketAddr,
        retransmit_ms: &[u64],
        unsolicited: mpsc::UnboundedSender<Unsolicited>,
        shutdown: Shutdown,
    ) -> Result<(Self, JoinHandle<()>), ClientError> {
        if retransmit_ms.is_empty() {
            return Err(ClientError::Protocol(
                "retransmit schedule is empty".to_owned(),
            ));
        }

        let socket = UdpSocket::bind(bind)
            .await
            .map_err(|e| ClientError::Io(format!("control: {e}")))?;
        let local_addr = socket
            .local_addr()
            .map_err(|e| ClientError::Io(format!("control: {e}")))?;
        let socket = Arc::new(socket);

        let shared = Arc::new(Shared {
            conn: RwLock::new(None),
            pending: Mutex::new(HashMap::new()),
            handshake: Mutex::new(None),
            unsolicited,
        });

        let task = tokio::spawn(read_loop(
            Arc::clone(&socket),
            Arc::clone(&shared),
            shutdown,
        ));

        let client = Self {
            socket,
            local_addr,
            shared,
            schedule: retransmit_ms
                .iter()
                .map(|ms| Duration::from_millis(*ms))
                .collect(),
            state_lock: tokio::sync::Mutex::new(()),
            handshake_lock: tokio::sync::Mutex::new(()),
        };

        Ok((client, task))
    }

    /// The bound control address (port 0 resolved).
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// The connection currently installed, if any.
    pub fn connection(&self) -> Option<Arc<Connection>> {
        self.shared.current()
    }

    /// Drops the connection and fails every outstanding request.
    pub fn close(&self) {
        self.shared.install(None);
    }

    /// Runs a handshake and installs the resulting connection.
    ///
    /// The request is retransmitted on the schedule with the same `pc_nonce`
    /// and txid. An authenticated accept returns the connection. A rejection
    /// is unauthenticated, so it is reported as [`ClientError::Rejected`] for
    /// the caller to treat as advisory.
    pub async fn handshake(&self, params: HandshakeParams) -> Result<Established, ClientError> {
        // One handshake at a time: they share the reply channel.
        let _one = self.handshake_lock.lock().await;

        let (tx, mut rx) = mpsc::unbounded_channel();
        *lock(&self.shared.handshake) = Some(tx);

        let outcome = self.run_handshake(&params, &mut rx).await;

        *lock(&self.shared.handshake) = None;

        let established = outcome?;

        // The flags are inside the authenticated response, so a downgrade cannot
        // be forced in transit. A device that answers plaintext to a request for
        // encryption is not used. Ending the connection frees the device at once,
        // so choosing to connect without encryption needs no takeover.
        if params.encrypt_data && !established.connection.is_encrypted() {
            let request = self.request(&established.connection, RequestKind::Disconnect);
            let _ = tokio::time::timeout(REFUSED_DISCONNECT_WAIT, request).await;

            self.shared.install(None);

            return Err(ClientError::EncryptionNotEnabled);
        }

        Ok(established)
    }

    /// The retransmission loop of a handshake.
    async fn run_handshake(
        &self,
        params: &HandshakeParams,
        replies: &mut mpsc::UnboundedReceiver<(SocketAddr, Vec<u8>)>,
    ) -> Result<Established, ClientError> {
        let pc_nonce = Nonce(random_bytes());

        // Key mode signs with the key itself, session mode with the session key.
        let (mode, session_id, secret): (_, _, Vec<u8>) = match &params.credential {
            Credential::Key(key) => (
                HandshakeMode::Key,
                SessionId::default(),
                key.as_bytes().to_vec(),
            ),
            Credential::Session { id, key } => {
                (HandshakeMode::Session, *id, key.as_bytes().to_vec())
            }
        };
        let request = C2S::Handshake(HandshakeRequest {
            mode,
            device_id: params.device_id,
            c5_nonce: params.c5_nonce,
            pc_nonce,
            session_id,
            data_port: params.data_port,
            pc_name: truncate_utf8(&params.pc_name, MAX_NAME_BYTES).to_owned(),
            encrypt_data: params.encrypt_data,
            takeover: params.takeover,
        });

        for (index, wait) in self.schedule.iter().enumerate() {
            let attempt = u8::try_from(index + 1).unwrap_or(u8::MAX);
            let datagram = encode_c2s(&request, attempt, HANDSHAKE_TXID, Auth::Handshake(&secret))
                .map_err(|e| ClientError::Protocol(e.to_string()))?;

            self.socket
                .send_to(&datagram, params.server)
                .await
                .map_err(|e| ClientError::Io(format!("handshake: {e}")))?;
            packets::sent(params.server, &datagram);

            // Accept the first usable answer until this transmission's wait is over.
            let deadline = Instant::now() + *wait;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let Ok(Some((src, bytes))) = timeout(left, replies.recv()).await else {
                    break;
                };

                if let Some(result) =
                    self.judge_reply(params, &credential_key(params), pc_nonce, src, &bytes)
                {
                    return result;
                }
            }
        }

        tracing::warn!(
            server = %params.server,
            attempts = self.schedule.len(),
            "handshake unanswered after every retransmission"
        );

        Err(ClientError::Timeout)
    }

    /// Decides what one handshake reply means: `None` to keep waiting.
    fn judge_reply(
        &self,
        params: &HandshakeParams,
        key_source: &KeySource<'_>,
        pc_nonce: Nonce,
        src: SocketAddr,
        bytes: &[u8],
    ) -> Option<Result<Established, ClientError>> {
        // Every early return below drops the reply; the log says why.
        if src != params.server {
            packets::dropped_with(
                src,
                bytes.len(),
                "foreign source",
                format_args!("handshake is with {}", params.server),
            );

            return None;
        }

        let decoded = match decode_s2c(bytes) {
            Ok(decoded) => decoded,
            Err(error) => {
                packets::dropped_with(src, bytes.len(), "decode error", error);

                return None;
            }
        };
        if decoded.header.txid != HANDSHAKE_TXID {
            packets::dropped_with(
                src,
                bytes.len(),
                "unexpected txid",
                format_args!("txid {}", decoded.header.txid),
            );

            return None;
        }
        let S2C::Handshake(response) = decoded.message else {
            packets::dropped(src, bytes.len(), "not a HANDSHAKE answer");

            return None;
        };

        // A rejection carries no tag: report it, but let the caller decide.
        if !response.accepted {
            return Some(Err(ClientError::Rejected {
                reason: response.reason,
                text: response.reason_text,
            }));
        }

        if response.conn_id == 0 {
            packets::dropped(src, bytes.len(), "accepted without a conn_id");

            return None;
        }

        // Derive the keys; in session mode the C5 must echo our session id.
        let session_key = match key_source {
            KeySource::Device(key) => {
                if response.session_id == SessionId::default() {
                    packets::dropped(src, bytes.len(), "accepted without a session id");

                    return None;
                }
                derive_session_key(key, &params.device_id, &response.session_id)
            }
            KeySource::Session { id, key } => {
                if response.session_id != **id {
                    packets::dropped(src, bytes.len(), "session id differs from ours");

                    return None;
                }
                SessionKey::clone(key)
            }
        };
        let conn_key = derive_conn_key(&session_key, &params.c5_nonce, &pc_nonce);

        // The accept is authentic only if it verifies under the new key.
        if !verify_message(bytes, &conn_key) {
            packets::dropped(src, bytes.len(), "trailer verification failed");

            return None;
        }

        let encrypted = response.data_flags & DATA_FLAG_ENCRYPTED != 0;

        let connection = Arc::new(Connection {
            server: params.server,
            device_id: params.device_id,
            conn_id: response.conn_id,
            key: conn_key,
            next_txid: AtomicU32::new(HANDSHAKE_TXID + 1),
            encrypted,
            last_unsolicited: AtomicU32::new(0),
        });
        self.shared.install(Some(Arc::clone(&connection)));

        Some(Ok(Established {
            connection,
            session_id: response.session_id,
            session_key,
        }))
    }

    /// Takes the lock that serializes state-changing requests.
    ///
    /// Hold it across a check-then-act sequence and send with
    /// [`request_locked`](Self::request_locked).
    pub async fn lock_state(&self) -> StateGuard<'_> {
        self.state_lock.lock().await
    }

    /// Whether a state-changing request holds the lock right now.
    pub fn state_change_in_flight(&self) -> bool {
        self.state_lock.try_lock().is_err()
    }

    /// Sends a request and waits for the answer.
    ///
    /// State-changing kinds ([`RequestKind::is_state_changing`]) take the
    /// state lock for the duration, so only one is outstanding. `PING` should
    /// use [`ping`](Self::ping).
    pub async fn request(&self, conn: &Arc<Connection>, kind: RequestKind) -> RequestResult {
        if kind.is_state_changing() {
            let _guard = self.state_lock.lock().await;

            return self.transact(conn, &kind, &self.schedule).await;
        }

        self.transact(conn, &kind, &self.schedule).await
    }

    /// Like [`request`](Self::request) for a caller that already holds the lock.
    pub async fn request_locked(
        &self,
        _guard: &StateGuard<'_>,
        conn: &Arc<Connection>,
        kind: RequestKind,
    ) -> RequestResult {
        self.transact(conn, &kind, &self.schedule).await
    }

    /// Sends one `PING` (never retransmitted) and waits up to `wait`.
    pub async fn ping(&self, conn: &Arc<Connection>, wait: Duration) -> RequestResult {
        self.transact(conn, &RequestKind::Ping, &[wait]).await
    }

    /// One request with its retransmissions.
    async fn transact(
        &self,
        conn: &Arc<Connection>,
        kind: &RequestKind,
        schedule: &[Duration],
    ) -> RequestResult {
        // A connection that is no longer installed must not reuse txids.
        let is_current = self
            .shared
            .current()
            .is_some_and(|current| Arc::ptr_eq(&current, conn));
        if !is_current {
            return RequestResult::Disconnected;
        }

        let txid = conn.take_txid();
        let (tx, mut rx) = oneshot::channel();
        lock(&self.shared.pending).insert(
            txid,
            Pending {
                expect: kind.control_type(),
                tx,
            },
        );

        let message = C2S::Session(SessionRequest {
            conn_id: conn.conn_id,
            kind: kind.clone(),
        });

        for (index, wait) in schedule.iter().enumerate() {
            let attempt = u8::try_from(index + 1).unwrap_or(u8::MAX);
            let Ok(datagram) = encode_c2s(&message, attempt, txid, Auth::Conn(&conn.key)) else {
                break;
            };

            match self.socket.send_to(&datagram, conn.server).await {
                Ok(_) => packets::sent(conn.server, &datagram),
                Err(e) => tracing::warn!("control send failed: {e}"),
            }

            match timeout(*wait, &mut rx).await {
                Ok(Ok(result)) => {
                    // The C5 refusing a request of ours is never expected.
                    if let RequestResult::Nack {
                        reason,
                        detail,
                        text,
                    } = &result
                    {
                        tracing::warn!(
                            txid,
                            reason = reason.name(),
                            detail,
                            text = %text,
                            "request {message} refused"
                        );
                    }

                    return result;
                }
                // The waiter was dropped: the connection ended.
                Ok(Err(_)) => return RequestResult::Disconnected,
                Err(_) => {}
            }
        }

        lock(&self.shared.pending).remove(&txid);

        // A ping is never retransmitted; its loop reports the miss itself.
        if schedule.len() > 1 {
            tracing::warn!(
                txid,
                attempts = schedule.len(),
                "request {message} unanswered after every retransmission"
            );
        }

        RequestResult::Timeout
    }
}

/// Key material used to derive the session key from a handshake answer.
enum KeySource<'a> {
    Device(&'a [u8]),
    Session {
        id: &'a SessionId,
        key: &'a SessionKey,
    },
}

/// Borrows the key material of a handshake's credential.
fn credential_key(params: &HandshakeParams) -> KeySource<'_> {
    match &params.credential {
        Credential::Key(key) => KeySource::Device(key.as_bytes()),
        Credential::Session { id, key } => KeySource::Session { id, key },
    }
}

/// Receives every datagram of the control socket until shutdown.
async fn read_loop(socket: Arc<UdpSocket>, shared: Arc<Shared>, mut shutdown: Shutdown) {
    let mut buf = vec![0u8; MAX_DATAGRAM_BYTES];

    loop {
        let received = tokio::select! {
            () = shutdown.wait() => return,
            received = socket.recv_from(&mut buf) => received,
        };

        match received {
            Ok((len, src)) => shared.dispatch(&buf[..len], src),

            // Windows reports an ICMP "port unreachable" for an earlier send as
            // a receive error; it says nothing about the socket.
            Err(e) if e.kind() == ErrorKind::ConnectionReset => {}

            Err(e) => {
                tracing::warn!("control receive failed: {e}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::encode_s2c;

    use super::*;

    const CONN_ID: u32 = 0x1234_5678;

    fn server() -> SocketAddr {
        ([192, 0, 2, 7], 47531).into()
    }

    /// A reader state with one installed connection and the receiving end of
    /// its unsolicited channel.
    fn shared_with_connection() -> (
        Shared,
        Arc<Connection>,
        mpsc::UnboundedReceiver<Unsolicited>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        let shared = Shared {
            conn: RwLock::new(None),
            pending: Mutex::new(HashMap::new()),
            handshake: Mutex::new(None),
            unsolicited: tx,
        };
        let connection = Arc::new(Connection {
            server: server(),
            device_id: DeviceId([1; 8]),
            conn_id: CONN_ID,
            key: ConnKey::from_bytes([7; 32]),
            next_txid: AtomicU32::new(HANDSHAKE_TXID + 1),
            encrypted: false,
            last_unsolicited: AtomicU32::new(0),
        });
        shared.install(Some(Arc::clone(&connection)));

        (shared, connection, rx)
    }

    /// An `EVENT` datagram signed with `key`.
    fn event_datagram(conn_id: u32, txid: u32, key: &ConnKey) -> Vec<u8> {
        let message = S2C::Event {
            conn_id,
            event: Event::CaptureState {
                state: CaptureState::Running,
                epoch: 3,
            },
        };

        encode_s2c(&message, 1, txid, Auth::Conn(key)).unwrap()
    }

    #[test]
    fn unsolicited_txid_must_strictly_increase() {
        // Property: an unsolicited datagram is delivered only if its txid is
        // greater than every accepted one, so replays and reordered copies drop.
        let (shared, connection, mut rx) = shared_with_connection();

        for (txid, delivered) in [(1, true), (2, true), (2, false), (1, false), (5, true)] {
            let datagram = event_datagram(CONN_ID, txid, &connection.key);
            shared.dispatch(&datagram, server());

            assert_eq!(rx.try_recv().is_ok(), delivered, "txid {txid}");
        }
    }

    #[test]
    fn unsolicited_requires_endpoint_connection_and_tag() {
        // Property: a wrong source, conn_id or key drops the datagram without
        // advancing the txid counter, so the genuine txid 1 still passes.
        let (shared, connection, mut rx) = shared_with_connection();
        let wrong_key = ConnKey::from_bytes([8; 32]);

        shared.dispatch(
            &event_datagram(CONN_ID, 1, &connection.key),
            ([192, 0, 2, 99], 47531).into(),
        );
        shared.dispatch(&event_datagram(CONN_ID + 1, 1, &connection.key), server());
        shared.dispatch(&event_datagram(CONN_ID, 1, &wrong_key), server());
        assert!(rx.try_recv().is_err());

        shared.dispatch(&event_datagram(CONN_ID, 1, &connection.key), server());
        assert!(matches!(
            rx.try_recv(),
            Ok(Unsolicited::Event {
                conn_id: CONN_ID,
                ..
            })
        ));
    }
}
