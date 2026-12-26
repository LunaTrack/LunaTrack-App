//! The orchestrator: [`Client`], the public entry point.
//!
//! It ties discovery, the registry, the control client and the data receiver
//! into one session state machine for the single active device:
//!
//! ```text
//! Idle <-> Discovered --connect/pair--> Pairing | Connecting --> Connected
//!                                                                  |   ^
//!                                         loss monitor restart     v   |
//!                                                             Recovering
//! Connected | Recovering --missed pings--> Offline --reconnect--> Connected
//! ```
//!
//! Operations that change the connection (`pair`, `connect`, `disconnect`,
//! `forget`, automatic reconnects) are serialized by one lock. State-changing
//! requests (capture, configure, device actions, update) are serialized by the
//! control client's state lock, so concurrent callers never meet `BUSY`.
//! Background tasks live in [`crate::supervisor`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver as FrameReceiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use protocol::{
    CONFIRM_VALUE, CaptureState, ConfigEntry, ConfigOp, Configure, ControlError, DeviceAction,
    DeviceId, DeviceInfo, EndingReason, Event, LogChunk, LogLevel as DeviceLevel, LogRead,
    MAX_IDENTITY_BYTES, ReasonCode, RequestKind, SessionEntry, SessionId, SessionPage,
    StatusResult, UpdateBegin, UpdateStatus, UpdateTicket, device_param, validate_device_key,
};
use sha2::{Digest, Sha256};
use tokio::sync::{MutexGuard, broadcast};
use tokio::task::JoinHandle;

use crate::config::ClientConfig;
use crate::control::{
    Connection, ControlClient, Credential, Established, HandshakeParams, RequestResult, StateGuard,
    Unsolicited,
};
use crate::discovery::{DiscoveredDevice, Discovery};
use crate::error::ClientError;
use crate::events::{
    CaptureView, ClientEvent, DeviceEvent, DeviceView, FrameTap, FrameUpdate, LeftOutReason,
    LogLevel, LogLine, SessionState, SessionView, StatsView, StreamStatsView,
};
use crate::firmware;
use crate::receiver::DataReceiver;
use crate::registry::{KnownDevice, Registry, format_device_id};
use crate::resume::{CaptureResume, LossCheck};
use crate::stored_logs::{self, AreaKey, JoinedLine, LineJoiner, PushCollector, PushedArea};
use crate::supervisor;
use crate::util::{Shutdown, ShutdownTrigger, lock, truncate_utf8, unix_ms};

/// Handshake attempts when the C5 answers `STALE_NONCE`.
const HANDSHAKE_TRIES: usize = 3;

/// Capacity of the event broadcast channel.
const EVENT_CAPACITY: usize = 256;

/// How long `disconnect` and `shutdown` wait for the `ACK` of `DISCONNECT`. A
/// retransmission would find the connection gone, so the first answer is the
/// only one; without it the connection counts as ended anyway.
const DISCONNECT_WAIT: Duration = Duration::from_millis(300);

/// How long an event about a camera wins over the camera bytes of `STATUS`
/// (`CONTROL_UDP.md`, "`STATUS` result").
const CAMERA_EVENT_WINS: Duration = Duration::from_secs(1);

/// Cameras of the device.
const CAMERAS: usize = 3;

/// Shortens `ms` to a duration.
fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

/// What [`Client::set_capture_restarting`] did once capture was out of the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestartOutcome {
    /// The values now in effect, or why the device refused them.
    pub set: Result<Configure, ClientError>,

    /// The new epoch, or why capture did not come back. `None` when capture was
    /// not running, so nothing had to restart.
    pub restart: Option<Result<u16, ClientError>>,
}

/// The device the session is about.
pub(crate) struct Active {
    pub device_id: DeviceId,
    pub name: String,

    /// The live connection; `None` while connecting or offline.
    pub conn: Option<Arc<Connection>>,
}

/// Mutable session data behind one mutex (never held across an await).
pub(crate) struct SessionData {
    pub state: SessionState,
    pub active: Option<Active>,

    /// Devices whose stored session the C5 refused.
    pub needs_pairing: HashSet<DeviceId>,

    /// Devices the user disconnected from; no automatic reconnect.
    pub suppressed: HashSet<DeviceId>,

    /// Devices that last answered plaintext although this PC requires
    /// encryption from them.
    pub encryption_refused: HashSet<DeviceId>,

    /// Holders named by `IN_USE` refusals, per device. Shown only while the
    /// device still reports a connection, so a stale name needs no clearing.
    pub in_use: HashMap<DeviceId, String>,

    /// When an automatic connection was last tried, per device.
    pub last_attempt: HashMap<DeviceId, Instant>,

    /// Increments with every new connection; stale tasks compare it.
    pub generation: u64,

    pub ping_task: Option<JoinHandle<()>>,

    /// Control counters. Like the receiver's, they belong to one connection:
    /// they survive epochs, restarts, disconnects and offline periods, and
    /// start over when the next connection is accepted.
    pub rtt_ms: Option<f32>,
    pub restarts: u32,
    pub last_restart_reason: Option<String>,

    /// The takeover of the offline device was already logged.
    pub takeover_noted: bool,

    /// The newest `UPDATE_STATUS` the device reported, by answer or `EVENT`.
    /// It outlives connections, because an update ends with a restart and the
    /// outcome arrives on the next one.
    pub latest_update: Option<UpdateStatus>,

    /// A firmware update runs, so automatic connection stays out of its way.
    pub auto_connect_held: bool,

    /// Cameras the device leaves out of capture and why, as far as this
    /// connection has learned. The receiver ignores their silence. Like the
    /// counters, it starts over with every connection.
    pub cameras_out: [Option<LeftOutReason>; CAMERAS],

    /// When an event last told about each camera. A `STATUS` answer can be
    /// older than that, so it is not believed for a while.
    pub camera_events: [Option<Instant>; CAMERAS],

    /// Whether capture goes on after the device lost its power during it.
    pub resume: CaptureResume,
}

/// How a `PONG` compares with the epoch the client follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PongCheck {
    /// Nothing to reconcile.
    Consistent,

    /// The device captures but the client has no accepted epoch.
    NoEpoch,

    /// The device is stopped but the client still follows an epoch.
    DeviceStopped,
}

/// What was last emitted, so unchanged values are not emitted again.
#[derive(Default)]
struct Published {
    devices: Option<Vec<DeviceView>>,
    session: Option<SessionView>,
}

/// The counters of all streams at one stats tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RateSample {
    pub at: Instant,

    /// Records seen per stream: released, duplicate and stale.
    pub records: [u64; 3],

    /// Frames decoded per stream.
    pub decoded: [u64; 3],
}

/// The counters at the start of the current rate period and the rates the
/// last full period gave.
#[derive(Default)]
pub(crate) struct RateState {
    pub period_start: Option<RateSample>,
    pub records_per_s: [f32; 3],
    pub decode_fps: [f32; 3],
}

/// `LOG` parts waiting for the rest of their line, and the stored logs the C5
/// is pushing, both of one connection.
#[derive(Default)]
pub(crate) struct DeviceLogs {
    conn_id: u32,
    joiner: LineJoiner,
    pushed: PushCollector,
}

impl DeviceLogs {
    /// Starts over when a message belongs to a newer connection: a line or an
    /// area of the old one never completes, and the C5 pushes it again.
    fn for_connection(&mut self, conn_id: u32) -> &mut Self {
        if self.conn_id != conn_id {
            *self = Self {
                conn_id,
                ..Self::default()
            };
        }
        self
    }
}

/// State shared between the [`Client`] handle and the background tasks.
pub(crate) struct Inner {
    pub config: ClientConfig,
    pub control: ControlClient,
    pub discovery: Discovery,
    pub receiver: DataReceiver,
    pub registry: Mutex<Registry>,
    pub session: Mutex<SessionData>,
    pub events: broadcast::Sender<ClientEvent>,
    published: Mutex<Published>,
    pub rates: Mutex<RateState>,
    pub device_logs: Mutex<DeviceLogs>,
    pub op_lock: tokio::sync::Mutex<()>,
    pub shutdown: ShutdownTrigger,
    pub shutdown_listener: Shutdown,

    /// Set by the first `stop_everything`, so the shutdown is logged once.
    stopping: AtomicBool,
    pub tasks: Mutex<Vec<JoinHandle<()>>>,
    frames: Mutex<Option<FrameReceiver<FrameUpdate>>>,
}

/// The PC-side networking core: discovery, pairing, control session and the
/// camera receive pipeline.
///
/// Dropping the client stops its tasks and threads; [`shutdown`](Self::shutdown)
/// does the same and waits for them.
pub struct Client {
    pub(crate) inner: Arc<Inner>,
}

impl Client {
    /// Binds the sockets, loads the registry and starts the background tasks.
    ///
    /// Must be called inside a tokio runtime.
    pub async fn start(config: ClientConfig) -> Result<Client, ClientError> {
        let registry = Registry::open(&config.state_dir)?;
        let (shutdown, listener) = ShutdownTrigger::new();
        let (notice_tx, notice_rx) = tokio::sync::mpsc::unbounded_channel();
        let (unsolicited_tx, unsolicited_rx) = tokio::sync::mpsc::unbounded_channel();

        let (receiver, frames) = DataReceiver::spawn(&config, notice_tx)?;
        let (discovery, discovery_task) = Discovery::start(
            config.discovery_bind,
            config.probe_target,
            ms(config.timing.discovery_expiry_ms),
            listener.clone(),
        )?;
        let (control, control_task) = ControlClient::start(
            config.control_bind,
            &config.timing.retransmit_ms,
            unsolicited_tx,
            listener.clone(),
        )
        .await?;

        let inner = Arc::new(Inner {
            config,
            control,
            discovery,
            receiver,
            registry: Mutex::new(registry),
            session: Mutex::new(SessionData {
                state: SessionState::Idle,
                active: None,
                needs_pairing: HashSet::new(),
                suppressed: HashSet::new(),
                encryption_refused: HashSet::new(),
                in_use: HashMap::new(),
                last_attempt: HashMap::new(),
                generation: 0,
                ping_task: None,
                rtt_ms: None,
                restarts: 0,
                last_restart_reason: None,
                takeover_noted: false,
                latest_update: None,
                auto_connect_held: false,
                cameras_out: [None; CAMERAS],
                camera_events: [None; CAMERAS],
                resume: CaptureResume::default(),
            }),
            events: broadcast::channel(EVENT_CAPACITY).0,
            published: Mutex::new(Published::default()),
            rates: Mutex::new(RateState::default()),
            device_logs: Mutex::new(DeviceLogs::default()),
            op_lock: tokio::sync::Mutex::new(()),
            shutdown,
            shutdown_listener: listener,
            stopping: AtomicBool::new(false),
            tasks: Mutex::new(vec![discovery_task, control_task]),
            frames: Mutex::new(Some(frames)),
        });

        supervisor::spawn_all(&inner, notice_rx, unsolicited_rx);
        tracing::info!(
            discovery = %inner.discovery.local_addr(),
            control = %inner.control.local_addr(),
            data_port = inner.receiver.local_port(),
            pc_name = %inner.config.pc_name,
            "client started, sockets bound"
        );
        inner.emit(
            LogLevel::Info,
            format!(
                "client started: discovery {}, control {}, data port {}",
                inner.discovery.local_addr(),
                inner.control.local_addr(),
                inner.receiver.local_port()
            ),
        );

        Ok(Client { inner })
    }

    /// A receiver of [`ClientEvent`]s; events sent before subscribing are not
    /// replayed (call [`devices`](Self::devices) and [`session`](Self::session)
    /// for the current values).
    pub fn subscribe(&self) -> broadcast::Receiver<ClientEvent> {
        self.inner.events.subscribe()
    }

    /// The channel of decoded frames; `None` after the first call.
    ///
    /// It is bounded and the newest frame wins, so a slow consumer only sees
    /// fewer frames and never delays decoding.
    pub fn take_frame_receiver(&self) -> Option<FrameReceiver<FrameUpdate>> {
        lock(&self.inner.frames).take()
    }

    /// Sets the frame tap. The tap runs on the decode threads for every
    /// decoded frame, before the UI pacer, so it must be cheap and must not
    /// block. Only the first call counts.
    pub fn set_frame_tap(&self, tap: FrameTap) {
        self.inner.receiver.set_tap(tap);
    }

    /// Discovered and paired devices.
    pub fn devices(&self) -> Vec<DeviceView> {
        self.inner.device_views()
    }

    /// The current session state.
    pub fn session(&self) -> SessionView {
        self.inner.session_view()
    }

    /// The current counters (rates are those of the last stats tick).
    pub fn stats(&self) -> StatsView {
        self.inner.stats_view()
    }

    /// Address of the discovery socket.
    pub fn discovery_addr(&self) -> SocketAddr {
        self.inner.discovery.local_addr()
    }

    /// Address of the control socket.
    pub fn control_addr(&self) -> SocketAddr {
        self.inner.control.local_addr()
    }

    /// Port of the data socket, as announced to the C5.
    pub fn data_port(&self) -> u16 {
        self.inner.receiver.local_port()
    }

    /// Broadcasts a `PROBE`; every C5 answers with a fresh `DISCOVERY`.
    pub async fn probe(&self) -> Result<(), ClientError> {
        self.inner.discovery.probe().await
    }

    /// Pairs with an unpaired device using its key and connects.
    ///
    /// The key must be 16 to 63 bytes. It is used for the handshake and then
    /// dropped; only the derived session is stored. `takeover` ends another
    /// PC's connection; without it a held device answers
    /// [`ClientError::InUse`].
    pub async fn pair(
        &self,
        device_id: DeviceId,
        key: String,
        takeover: bool,
    ) -> Result<(), ClientError> {
        validate_device_key(key.as_bytes())
            .map_err(|e| ClientError::InvalidKey(format!("{} bytes, expected 16 to 63", e.0)))?;

        let op = self.inner.op_lock.lock().await;

        // Pairing starts over: a stored choice was about the device as it was then.
        let attempt = Attempt {
            key: Some(key),
            encrypt_data: Some(self.inner.config.encrypt_data),
        };

        self.inner
            .establish(&op, device_id, attempt, false, takeover)
            .await
    }

    /// Like [`pair`](Self::pair) for a device whose encryption is off: this
    /// PC then does not require encryption from it. The user's deliberate
    /// choice after [`ClientError::EncryptionNotEnabled`].
    pub async fn pair_without_encryption(
        &self,
        device_id: DeviceId,
        key: String,
        takeover: bool,
    ) -> Result<(), ClientError> {
        validate_device_key(key.as_bytes())
            .map_err(|e| ClientError::InvalidKey(format!("{} bytes, expected 16 to 63", e.0)))?;

        let op = self.inner.op_lock.lock().await;

        let attempt = Attempt {
            key: Some(key),
            encrypt_data: Some(false),
        };

        self.inner
            .establish(&op, device_id, attempt, false, takeover)
            .await
    }

    /// Connects to a paired device with its stored session (no key needed).
    /// While another PC holds the device this fails with
    /// [`ClientError::InUse`], unless `takeover` asks to end its connection.
    pub async fn connect(&self, device_id: DeviceId, takeover: bool) -> Result<(), ClientError> {
        let op = self.inner.op_lock.lock().await;

        if lock(&self.inner.registry).get(&device_id).is_none() {
            return Err(ClientError::NotPaired);
        }
        if self.inner.is_connected_to(&device_id) {
            return Ok(());
        }

        // An explicit request lifts an earlier explicit disconnect.
        lock(&self.inner.session).suppressed.remove(&device_id);

        self.inner
            .establish(&op, device_id, Attempt::default(), false, takeover)
            .await
    }

    /// Leaves the device with `DISCONNECT`, which also stops capture, and does
    /// not reconnect it automatically until `connect` is called.
    pub async fn disconnect(&self) -> Result<(), ClientError> {
        let op = self.inner.op_lock.lock().await;

        self.inner.disconnect_locked(&op).await;

        Ok(())
    }

    /// Removes a device from the registry (PC-local; the device keeps its
    /// session). Disconnects first if it is the active device.
    pub async fn forget(&self, device_id: DeviceId) -> Result<(), ClientError> {
        let op = self.inner.op_lock.lock().await;

        let is_active = lock(&self.inner.session)
            .active
            .as_ref()
            .is_some_and(|a| a.device_id == device_id);
        if is_active {
            self.inner.disconnect_locked(&op).await;
        }

        let removed = lock(&self.inner.registry).remove(&device_id)?;
        if !removed {
            return Err(ClientError::UnknownDevice);
        }

        {
            let mut session = lock(&self.inner.session);
            session.needs_pairing.remove(&device_id);
            session.suppressed.remove(&device_id);
            session.encryption_refused.remove(&device_id);
            session.in_use.remove(&device_id);
            session.last_attempt.remove(&device_id);
        }
        tracing::info!(device = %device_id.short(), "device forgotten");
        self.inner.emit(
            LogLevel::Info,
            format!("forgot device {}", format_device_id(&device_id)),
        );
        self.inner.publish_all();

        Ok(())
    }

    /// Enables or disables automatic connection to a paired device.
    pub async fn set_auto_connect(
        &self,
        device_id: DeviceId,
        enabled: bool,
    ) -> Result<(), ClientError> {
        lock(&self.inner.registry).set_auto_connect(&device_id, enabled)?;
        self.inner.publish_devices();

        Ok(())
    }

    /// Starts capture and returns the new epoch.
    pub async fn start_capture(&self) -> Result<u16, ClientError> {
        self.inner.change_capture(RequestKind::Start).await
    }

    /// Stops capture. It does not go on by itself afterwards, even when the
    /// device is lost before it answers.
    pub async fn stop_capture(&self) -> Result<(), ClientError> {
        lock(&self.inner.session).resume.cancel();
        let result = self.inner.change_capture(RequestKind::Stop).await;

        // An automatic restart may have started an epoch in the meantime.
        lock(&self.inner.session).resume.cancel();

        result.map(|_| ())
    }

    /// Starts capture again if the device lost its power for a moment during
    /// it, and returns the new epoch. `None` when capture stays as it is: there
    /// was no such loss, or the device was off for longer than
    /// [`Timing::resume_max_off_ms`](crate::config::Timing::resume_max_off_ms),
    /// did not restart, or loses its power again and again.
    ///
    /// Call it after a reconnect, once the device has its settings. A loss is
    /// decided about once.
    pub async fn resume_capture(&self) -> Result<Option<u16>, ClientError> {
        self.inner.resume_capture().await
    }

    /// Restarts capture and returns the new epoch.
    pub async fn restart_capture(&self) -> Result<u16, ClientError> {
        self.inner.change_capture(RequestKind::Restart).await
    }

    /// Asks the device for its status: capture state, counters of the C5 and
    /// the AG32, camera flags and Wi-Fi figures.
    pub async fn status(&self) -> Result<StatusResult, ClientError> {
        let acked = self.inner.request_ack(RequestKind::Status).await?;
        let status = decoded("STATUS", StatusResult::decode(&acked.bytes))?;

        self.inner
            .apply_camera_status(acked.generation, status.cameras);

        Ok(status)
    }

    /// Runs a `CONFIGURE_CAPTURE` request (camera and LED parameters) and
    /// returns the values now in effect, in request order.
    ///
    /// A refusal names the offending entry in [`ClientError::Nack`].
    pub async fn configure_capture(&self, request: Configure) -> Result<Configure, ClientError> {
        let acked = self
            .inner
            .request_ack(RequestKind::ConfigureCapture(request))
            .await?;

        decoded("CONFIGURE_CAPTURE", Configure::decode(&acked.bytes))
    }

    /// Runs a `CONFIGURE_DEVICE` request (encryption policy, logging, Wi-Fi,
    /// name, ...) and returns the values now in effect.
    pub async fn configure_device(&self, request: Configure) -> Result<Configure, ClientError> {
        let acked = self
            .inner
            .request_ack(RequestKind::ConfigureDevice(request))
            .await?;

        let reply = decoded("CONFIGURE_DEVICE", Configure::decode(&acked.bytes))?;
        self.inner.adopt_device_name(&reply);

        Ok(reply)
    }

    /// Sets capture parameters that need capture stopped (`ROI_SCALE`,
    /// `TURBO_ENABLE`, `FPS_TARGET`, `FPS_UNLOCK`) or that corrupt frames for a
    /// moment, which reads as loss (moving the ROI window). Running capture is
    /// stopped and started again around the `SET`, even when the device
    /// refuses it.
    ///
    /// The error is the failed `STOP`, in which case nothing else was sent.
    pub async fn set_capture_restarting(
        &self,
        entries: Vec<ConfigEntry>,
    ) -> Result<RestartOutcome, ClientError> {
        self.inner
            .set_restarting(Configure {
                op: ConfigOp::Set,
                entries,
            })
            .await
    }

    /// Reads the device identity: firmware versions, uptime, faults and the
    /// image flags.
    pub async fn device_info(&self) -> Result<DeviceInfo, ClientError> {
        let acked = self.inner.request_ack(RequestKind::DeviceInfo).await?;

        decoded("DEVICE_INFO", DeviceInfo::decode(&acked.bytes))
    }

    /// Sends a `DEVICE_ACTION` and returns the `ACK` result bytes (only
    /// `LIST_SESSIONS` has any).
    ///
    /// After an action that restarts the C5 the connection is marked lost at
    /// once (see [`reboot`](Self::reboot)); a `REBOOT_AG32` leaves a plaintext
    /// one up but stopped, and an encrypted one lost too.
    pub async fn device_action(&self, action: DeviceAction) -> Result<Vec<u8>, ClientError> {
        let acked = self
            .inner
            .request_ack(RequestKind::DeviceAction(action.clone()))
            .await?;
        self.inner.apply_action(&action, acked.generation);

        Ok(acked.bytes)
    }

    /// Restarts the C5. The device answers first and restarts 200 ms later, so
    /// the connection ends unannounced: the session goes `Offline` right away
    /// and the automatic connection reconnects when the device is back.
    pub async fn reboot(&self) -> Result<(), ClientError> {
        self.device_action(DeviceAction::Reboot).await.map(|_| ())
    }

    /// Resets the AG32 and re-sends the saved capture profile. Capture ends
    /// stopped; start it again. On an encrypted connection the device answers
    /// at once and ends the connection, so the session goes `Offline` and the
    /// automatic connection reconnects; `AG32_REBOOTED` arrives on the new one.
    pub async fn reboot_ag32(&self) -> Result<(), ClientError> {
        self.device_action(DeviceAction::RebootAg32)
            .await
            .map(|_| ())
    }

    /// Restarts the C5 into setup mode (its access point and setup page). Like
    /// [`reboot`](Self::reboot), it ends the connection; the device does not
    /// rejoin Wi-Fi until setup mode is left.
    pub async fn enter_setup(&self) -> Result<(), ClientError> {
        self.device_action(DeviceAction::EnterSetup)
            .await
            .map(|_| ())
    }

    /// Erases Wi-Fi credentials, sessions and settings on the device (its key
    /// stays) and restarts it into setup mode. The device forgets this PC's
    /// session, so pairing is needed again.
    pub async fn factory_reset(&self) -> Result<(), ClientError> {
        self.device_action(DeviceAction::FactoryReset {
            confirm: CONFIRM_VALUE,
        })
        .await
        .map(|_| ())
    }

    /// Lists the sessions stored on the device, asking page by page.
    pub async fn list_sessions(&self) -> Result<Vec<SessionEntry>, ClientError> {
        let mut entries = Vec::new();

        loop {
            let first = u8::try_from(entries.len()).unwrap_or(u8::MAX);
            let bytes = self
                .device_action(DeviceAction::ListSessions { first })
                .await?;
            let page = decoded("LIST_SESSIONS", SessionPage::decode(&bytes))?;

            // An empty page ends the list whatever its total says, so a wrong
            // total cannot keep this asking.
            let ended = page.entries.is_empty();
            entries.extend(page.entries);

            if ended || entries.len() >= usize::from(page.total) {
                return Ok(entries);
            }
        }
    }

    /// Removes a stored session; an all-zero id removes every session except
    /// this connection's. The device refuses to revoke the current one.
    pub async fn revoke_session(&self, session_id: SessionId) -> Result<(), ClientError> {
        self.device_action(DeviceAction::RevokeSession(session_id))
            .await
            .map(|_| ())
    }

    /// Reads the update state of the device and remembers it (see
    /// [`update_status_cached`](Self::update_status_cached)).
    pub async fn update_status(&self) -> Result<UpdateStatus, ClientError> {
        let acked = self.inner.request_ack(RequestKind::UpdateStatus).await?;
        let status = decoded("UPDATE_STATUS", UpdateStatus::decode(&acked.bytes))?;

        lock(&self.inner.session).latest_update = Some(status.clone());

        Ok(status)
    }

    /// The newest update state the device reported, by an `UPDATE_STATUS`
    /// answer or an `UPDATE_PROGRESS` event; it survives the restart into the
    /// new image. `None` before the first report.
    pub fn update_status_cached(&self) -> Option<UpdateStatus> {
        lock(&self.inner.session).latest_update.clone()
    }

    /// Sends a firmware image to the device: `UPDATE_BEGIN` with the image's
    /// SHA-256, then the image over the TCP socket the device opens, and waits
    /// for the device to close it.
    ///
    /// `version` is shown by the device (cut to 32 bytes). Capture must be
    /// stopped. This neither verifies nor installs anything: poll
    /// [`update_status`](Self::update_status) until `Ready` or `Failed`, then
    /// call [`reboot`](Self::reboot), wait for the reconnect and poll until
    /// `Confirmed` or `RolledBack` with `target` equal to
    /// [`firmware_identity`](crate::firmware_identity) of the image.
    pub async fn upload_firmware(&self, image: &[u8], version: &str) -> Result<(), ClientError> {
        let (addr, ticket) = self.begin_firmware(image, version).await?;

        firmware::send_image(addr, &ticket, image).await?;

        tracing::info!(
            image_bytes = image.len(),
            "firmware upload finished; device closed the socket"
        );
        self.inner
            .emit(LogLevel::Info, "firmware upload finished".to_owned());

        Ok(())
    }

    /// `UPDATE_BEGIN` for `image`: where to send it, and the token to send first.
    pub(crate) async fn begin_firmware(
        &self,
        image: &[u8],
        version: &str,
    ) -> Result<(SocketAddr, UpdateTicket), ClientError> {
        // A zero length would cancel a pending update instead of starting one.
        let image_bytes = u32::try_from(image.len())
            .ok()
            .filter(|&bytes| bytes > 0)
            .ok_or_else(|| ClientError::Protocol("firmware image size is not usable".to_owned()))?;
        let begin = UpdateBegin {
            image_bytes,
            sha256: Sha256::digest(image).into(),
            version: truncate_utf8(version, MAX_IDENTITY_BYTES).to_owned(),
        };

        let acked = self
            .inner
            .request_ack(RequestKind::UpdateBegin(begin))
            .await?;
        let ticket = decoded("UPDATE_BEGIN", UpdateTicket::decode(&acked.bytes))?;

        // The update socket is on the same host as the control endpoint.
        let addr = SocketAddr::new(acked.conn.server().ip(), ticket.port);
        tracing::info!(%addr, image_bytes, version, "firmware upload started");
        self.inner.emit(
            LogLevel::Info,
            format!("uploading firmware {version} ({image_bytes} bytes)"),
        );

        Ok((addr, ticket))
    }

    /// Cancels a pending update (`UPDATE_BEGIN` with zero bytes). Without one the
    /// device accepts this and does nothing. A verified image stays.
    pub async fn cancel_update(&self) -> Result<(), ClientError> {
        let begin = UpdateBegin {
            image_bytes: 0,
            sha256: [0; 32],
            version: String::new(),
        };

        self.inner
            .request_ack(RequestKind::UpdateBegin(begin))
            .await
            .map(|_| ())
    }

    /// Keeps automatic connection from acting, or lets it again.
    pub(crate) fn hold_auto_connect(&self, held: bool) {
        lock(&self.inner.session).auto_connect_held = held;
    }

    /// Connects to `device` again without showing every attempt, like the
    /// automatic connection does with an offline device. Does nothing while
    /// connected.
    pub(crate) async fn reconnect_for_update(&self, device: DeviceId) -> Result<(), ClientError> {
        let op = self.inner.op_lock.lock().await;

        if self.inner.is_connected_to(&device) {
            return Ok(());
        }

        let quiet = {
            let mut session = lock(&self.inner.session);

            session.suppressed.remove(&device);

            matches!(session.state, SessionState::Offline)
                && session
                    .active
                    .as_ref()
                    .is_some_and(|a| a.device_id == device)
        };

        self.inner
            .establish(&op, device, Attempt::default(), quiet, false)
            .await
    }

    /// The device this client is connected to or trying to reach.
    pub(crate) fn active_device(&self) -> Option<DeviceId> {
        lock(&self.inner.session)
            .active
            .as_ref()
            .map(|active| active.device_id)
    }

    /// Ends the connection with `DISCONNECT`, so the device is free at once,
    /// then stops all tasks and threads and closes the sockets.
    pub async fn shutdown(self) {
        self.inner.send_disconnect().await;
        self.inner.stop_everything();

        // The tasks were aborted; wait until they are gone.
        let handles: Vec<_> = lock(&self.inner.tasks).drain(..).collect();
        for handle in handles {
            let _ = handle.await;
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.inner.stop_everything();
    }
}

/// The name of a camera fault code (`CONTROL_UART.md`).
fn camera_fault_name(fault: u8) -> &'static str {
    match fault {
        1 => "not found",
        2 => "SCCB timeout",
        3 => "mux failed",
        4 => "register verify failed",
        5 => "no frames",
        _ => "unknown fault",
    }
}

/// Which cameras are left out, for the receiver.
fn out_mask(cameras: &[Option<LeftOutReason>; CAMERAS]) -> [bool; CAMERAS] {
    cameras.map(|reason| reason.is_some())
}

/// What a connection attempt takes beyond the stored device.
#[derive(Default)]
pub(crate) struct Attempt {
    /// The device key for pairing, dropped after the handshake.
    pub key: Option<String>,

    /// Whether to require encryption, stored only if the attempt succeeds; by
    /// default what is stored for the device.
    pub encrypt_data: Option<bool>,
}

/// The name of a `DATA_ENCRYPTION` policy value.
fn policy_name(policy: u8) -> String {
    match policy {
        0 => "off".to_owned(),
        1 => "allowed".to_owned(),
        2 => "required".to_owned(),
        other => format!("unknown ({other})"),
    }
}

/// Turns a failed decode of an `ACK` result into a protocol error.
fn decoded<T>(what: &str, result: Result<T, ControlError>) -> Result<T, ClientError> {
    result.map_err(|e| ClientError::Protocol(format!("bad {what} result: {e}")))
}

/// A successful `ACK`: its result bytes and the connection it came over.
struct Acked {
    bytes: Vec<u8>,
    conn: Arc<Connection>,

    /// Generation of the connection when the request was made.
    generation: u64,
}

/// Maps a request outcome that is not the expected answer to an error.
fn request_error(result: RequestResult) -> ClientError {
    match result {
        RequestResult::Nack {
            reason,
            detail,
            text,
        } => ClientError::Nack {
            reason,
            detail,
            text,
        },
        RequestResult::Timeout => ClientError::Timeout,
        RequestResult::Disconnected => ClientError::Disconnected,
        other => ClientError::Protocol(format!("unexpected answer {other:?}")),
    }
}

impl Inner {
    // ----- events and views ------------------------------------------------

    /// Logs a line to `tracing` and to subscribers.
    pub(crate) fn log(&self, level: LogLevel, message: impl Into<String>) {
        let message = message.into();

        match level {
            LogLevel::Info => tracing::info!("{message}"),
            LogLevel::Warn => tracing::warn!("{message}"),
            LogLevel::Error => tracing::error!("{message}"),
        }

        self.emit(level, message);
    }

    /// Sends a line to subscribers only.
    ///
    /// For events that the caller logs to `tracing` itself, with fields. Only
    /// user-relevant INFO and above belongs here; the UI is no place for
    /// packet traces.
    pub(crate) fn emit(&self, level: LogLevel, message: String) {
        // No subscriber is not an error.
        let _ = self.events.send(ClientEvent::Log(LogLine {
            ts_unix_ms: unix_ms(),
            level,
            message,
        }));
    }

    /// Emits the device list.
    pub(crate) fn publish_devices(&self) {
        let devices = self.device_views();

        let mut published = lock(&self.published);
        if published.devices.as_ref() != Some(&devices) {
            published.devices = Some(devices.clone());
            let _ = self.events.send(ClientEvent::Devices(devices));
        }
    }

    /// Emits the session state if it changed.
    pub(crate) fn publish_session(&self) {
        let view = self.session_view();

        let mut published = lock(&self.published);
        if published.session.as_ref() != Some(&view) {
            published.session = Some(view.clone());
            let _ = self.events.send(ClientEvent::Session(view));
        }
    }

    /// Emits both after a state change (the device list shows `connected`).
    pub(crate) fn publish_all(&self) {
        self.publish_session();
        self.publish_devices();
    }

    /// Drops the `IN_USE` holder names of devices that report themselves free,
    /// so a later holder is never shown under an earlier one's name.
    pub(crate) fn forget_free_holders(&self) {
        let free: Vec<DeviceId> = self
            .discovery
            .snapshot()
            .into_iter()
            .filter(|d| !d.active)
            .map(|d| d.device_id)
            .collect();

        let changed = {
            let mut session = lock(&self.session);
            let before = session.in_use.len();
            session.in_use.retain(|id, _| !free.contains(id));
            session.in_use.len() != before
        };

        if changed {
            self.publish_devices();
        }
    }

    /// Merges the registry, the discovery table and the session into views.
    pub(crate) fn device_views(&self) -> Vec<DeviceView> {
        let known: Vec<KnownDevice> = lock(&self.registry).devices().to_vec();
        let discovered = self.discovery.snapshot();
        let (connected, needs_pairing, encryption_refused, in_use) = {
            let session = lock(&self.session);
            let connected = match (&session.state, &session.active) {
                (SessionState::Connected { .. } | SessionState::Recovering { .. }, Some(a)) => {
                    Some(a.device_id)
                }
                _ => None,
            };

            (
                connected,
                session.needs_pairing.clone(),
                session.encryption_refused.clone(),
                session.in_use.clone(),
            )
        };

        let mut views: BTreeMap<[u8; 8], DeviceView> = BTreeMap::new();

        for device in &known {
            views.insert(
                device.device_id.0,
                DeviceView {
                    device_id: format_device_id(&device.device_id),
                    name: device.name.clone(),
                    addr: device.last_addr.map(|a| a.to_string()),
                    discovered: false,
                    active: false,
                    paired: true,
                    connected: false,
                    needs_pairing: false,
                    in_use_by: None,
                    auto_connect: device.auto_connect,
                    encrypt_data: device.encrypt_data,
                    encryption_refused: false,
                    last_seen_unix_ms: Some(device.last_seen_unix_ms),
                },
            );
        }

        for device in &discovered {
            let view = views
                .entry(device.device_id.0)
                .or_insert_with(|| DeviceView {
                    device_id: format_device_id(&device.device_id),
                    name: device.name.clone(),
                    addr: None,
                    discovered: true,
                    active: false,
                    paired: false,
                    connected: false,
                    needs_pairing: false,
                    in_use_by: None,
                    auto_connect: false,
                    encrypt_data: self.config.encrypt_data,
                    encryption_refused: false,
                    last_seen_unix_ms: None,
                });
            view.name.clone_from(&device.name);
            view.addr = Some(device.addr.to_string());
            view.discovered = true;
            view.active = device.active;
            view.last_seen_unix_ms =
                Some(unix_ms().saturating_sub(device.last_seen.elapsed().as_millis() as u64));
        }

        for (key, view) in &mut views {
            let id = DeviceId(*key);
            view.connected = connected == Some(id);
            view.needs_pairing = needs_pairing.contains(&id);
            view.encryption_refused = encryption_refused.contains(&id);
            if view.connected {
                view.active = true;
            }

            // A name learned while the device was held means nothing once it
            // reports itself free (or serves this client).
            if view.active && !view.connected {
                view.in_use_by = in_use.get(&id).cloned();
            }
        }

        views.into_values().collect()
    }

    /// The session as a view.
    pub(crate) fn session_view(&self) -> SessionView {
        let session = lock(&self.session);

        SessionView {
            state: session.state.clone(),
            device_id: session
                .active
                .as_ref()
                .map(|a| format_device_id(&a.device_id)),
            device_name: session.active.as_ref().map(|a| a.name.clone()),
            encrypted: session
                .active
                .as_ref()
                .and_then(|a| a.conn.as_ref())
                .is_some_and(|conn| conn.is_encrypted()),
        }
    }

    /// Counters from the receiver plus the control statistics.
    pub(crate) fn stats_view(&self) -> StatsView {
        let snapshot = self.receiver.snapshot();
        let rates = lock(&self.rates);
        let session = lock(&self.session);

        let streams = (0..3)
            .map(|stream| {
                let s = &snapshot.streams[stream];

                StreamStatsView {
                    stream: stream as u8,
                    records_per_s: rates.records_per_s[stream],
                    chunks_lost: s.sequencer.lost,
                    duplicates: s.sequencer.duplicates,
                    stale: s.sequencer.stale,
                    frames_decoded: s.frames_decoded,
                    frames_discarded: s.frames_discarded,
                    window_decoded: s.window_decoded,
                    window_discarded: s.window_discarded,
                    decode_fps: rates.decode_fps[stream],
                    frames_forwarded: snapshot.forwarded[stream],
                    frames_superseded: snapshot.superseded[stream],
                    excluded: session.cameras_out[stream].is_some(),
                    excluded_reason: session.cameras_out[stream],
                }
            })
            .collect();

        StatsView {
            streams,
            control: crate::events::ControlStatsView {
                ping_rtt_ms: session.rtt_ms,
                restarts: session.restarts,
                last_restart_reason: session.last_restart_reason.clone(),
            },
            bad_datagrams: snapshot.bad_datagrams,
            foreign_datagrams: snapshot.foreign_datagrams,
        }
    }

    // ----- state helpers ---------------------------------------------------

    /// The state to rest in when no device is connected.
    pub(crate) fn idle_state(&self) -> SessionState {
        if self.discovery.snapshot().is_empty() {
            SessionState::Idle
        } else {
            SessionState::Discovered
        }
    }

    /// Moves between `Idle` and `Discovered` as devices come and go.
    pub(crate) fn refresh_idle_state(&self) {
        let wanted = self.idle_state();

        let changed = {
            let mut session = lock(&self.session);
            let resting = matches!(session.state, SessionState::Idle | SessionState::Discovered);
            let changed = resting && session.state != wanted;
            if changed {
                session.state = wanted;
            }
            changed
        };

        if changed {
            self.publish_session();
        }
    }

    /// Whether the session is connected (or recovering) with `device_id`.
    fn is_connected_to(&self, device_id: &DeviceId) -> bool {
        let session = lock(&self.session);

        matches!(
            session.state,
            SessionState::Connected { .. } | SessionState::Recovering { .. }
        ) && session
            .active
            .as_ref()
            .is_some_and(|a| a.device_id == *device_id)
    }

    /// The live connection and its generation, for a request.
    pub(crate) fn require_connection(
        &self,
        allow_recovering: bool,
    ) -> Result<(Arc<Connection>, u64), ClientError> {
        let session = lock(&self.session);

        match &session.state {
            SessionState::Connected { .. } => {}
            SessionState::Recovering { .. } if allow_recovering => {}
            SessionState::Recovering { .. } => {
                return Err(ClientError::Busy("capture is restarting"));
            }
            _ => return Err(ClientError::NotConnected),
        }

        let conn = session
            .active
            .as_ref()
            .and_then(|a| a.conn.clone())
            .ok_or(ClientError::NotConnected)?;

        Ok((conn, session.generation))
    }

    /// Sets `Connected` if `generation` is still current and the session is
    /// connected or recovering. Returns whether it applied.
    pub(crate) fn set_connected(
        &self,
        generation: u64,
        capture: CaptureView,
        epoch: Option<u16>,
    ) -> bool {
        let applied = {
            let mut session = lock(&self.session);
            let live = matches!(
                session.state,
                SessionState::Connected { .. } | SessionState::Recovering { .. }
            );
            let applied = live && session.generation == generation;
            if applied {
                session.state = SessionState::Connected { capture, epoch };
                if epoch.is_some() {
                    session.resume.capturing(Instant::now());
                }
            }
            applied
        };

        if applied {
            self.publish_session();
        }

        applied
    }

    /// The device ended the connection of `generation` for another holder
    /// (`CONNECTION_ENDING` `TAKEN_OVER` or `REPLACED`): `TakenOver`, and no
    /// automatic reconnect, or the two holders would take turns.
    pub(crate) fn taken_over(&self, generation: u64, by: Option<String>) {
        let device_id = {
            let mut session = lock(&self.session);
            let live = matches!(
                session.state,
                SessionState::Connected { .. } | SessionState::Recovering { .. }
            );
            if !live || session.generation != generation {
                return;
            }

            session.state = SessionState::TakenOver { by: by.clone() };
            session.rtt_ms = None;
            let device_id = session.active.as_mut().map(|active| {
                active.conn = None;
                active.device_id
            });
            if let Some(id) = device_id {
                session.suppressed.insert(id);
            }
            device_id
        };

        self.teardown();
        if let Some(id) = device_id {
            self.discovery.forget(&id);
        }

        let message = match &by {
            Some(name) => format!("device taken over by {name:?}"),
            None => "connection replaced by this device's session from elsewhere".to_owned(),
        };
        tracing::warn!(generation, "{message}");
        self.emit(LogLevel::Warn, message);
        self.publish_all();
    }

    /// The device ended the connection of `generation` but stays available
    /// (`REKEY`, `IDLE`): offline, with the next automatic attempt due now.
    fn reconnect_soon(&self, generation: u64, why: &'static str) {
        let device_id = lock(&self.session).active.as_ref().map(|a| a.device_id);

        self.go_offline(generation, why);
        if let Some(id) = device_id {
            lock(&self.session).last_attempt.remove(&id);
        }
    }

    /// Stops the ping task, the receiver and the control connection.
    pub(crate) fn teardown(&self) {
        if let Some(task) = lock(&self.session).ping_task.take() {
            task.abort();
        }

        self.receiver.stop();
        self.receiver.clear_peer();
        self.control.close();
    }

    /// Declares the connection of `generation` lost: `Offline`, receiver
    /// stopped. `why` is the log line. Called by the ping task when the device
    /// stops answering, and after a `DEVICE_ACTION` that restarts the device;
    /// the ping task then ends by itself.
    pub(crate) fn go_offline(&self, generation: u64, why: &'static str) {
        let lost = {
            let mut session = lock(&self.session);
            let live = matches!(
                session.state,
                SessionState::Connected { .. } | SessionState::Recovering { .. }
            );
            let mut lost = None;
            if live && session.generation == generation {
                session.state = SessionState::Offline;
                session.takeover_noted = false;
                session.rtt_ms = None;
                if let Some(active) = session.active.as_mut() {
                    active.conn = None;
                    lost = Some(active.device_id);
                }
                if let Some(device_id) = lost {
                    session.resume.lost(device_id);
                }
            }
            lost
        };

        if let Some(device_id) = lost {
            // Its last DISCOVERY predates the loss; whether the device is free
            // now must be learned from a new one.
            self.discovery.forget(&device_id);
            self.receiver.stop();
            self.receiver.clear_peer();
            self.control.close();
            tracing::warn!(device = %device_id.short(), generation, "{why}");
            self.emit(LogLevel::Warn, why.to_owned());
            self.publish_all();
        }
    }

    /// Applies a `PONG`: capture state and round-trip time.
    ///
    /// Returns how the device's capture state compares with what the client
    /// follows, so the ping loop can reconcile a persistent mismatch.
    pub(crate) fn on_pong(
        &self,
        generation: u64,
        capture: CaptureState,
        rtt: Duration,
    ) -> PongCheck {
        self.apply_capture_state(generation, capture, Some(rtt))
    }

    /// Shows the capture state the device reported, in a `PONG` (with its
    /// round-trip time) or an `EVENT`, and compares it with the followed epoch.
    fn apply_capture_state(
        &self,
        generation: u64,
        capture: CaptureState,
        rtt: Option<Duration>,
    ) -> PongCheck {
        // While a capture change is in flight the report may predate it.
        let changing = self.control.state_change_in_flight();

        let (changed, check) = {
            let mut session = lock(&self.session);
            if session.generation != generation {
                return PongCheck::Consistent;
            }
            if let Some(rtt) = rtt {
                session.rtt_ms = Some(rtt.as_secs_f32() * 1000.0);
                session.resume.heard(Instant::now());
            }

            match &mut session.state {
                SessionState::Connected {
                    capture: shown,
                    epoch,
                } if !changing => {
                    // The device captures but no epoch was accepted (the START
                    // or RESTART answer was lost), or it stopped behind our back.
                    let check = match (epoch.is_some(), capture) {
                        (false, CaptureState::Running | CaptureState::Starting) => {
                            PongCheck::NoEpoch
                        }
                        (true, CaptureState::Stopped) => PongCheck::DeviceStopped,
                        _ => PongCheck::Consistent,
                    };
                    let changed = *shown != CaptureView::from(capture);
                    *shown = capture.into();

                    (changed, check)
                }
                _ => (false, PongCheck::Consistent),
            }
        };

        if changed {
            self.publish_session();
        }

        check
    }

    /// The device captures without an epoch we follow: ask for a fresh one.
    ///
    /// A running epoch is never adopted: the decoders need sequence 0 and a
    /// frame start, which only a new epoch guarantees.
    pub(crate) async fn reconcile_restart(&self, generation: u64) {
        let Ok((conn, current)) = self.require_connection(false) else {
            return;
        };
        if current != generation {
            return;
        }

        self.refresh_cameras().await;
        let guard = self.control.lock_state().await;

        // The user may have started capture while we waited for the lock.
        let still_missing = {
            let session = lock(&self.session);
            session.generation == generation
                && matches!(session.state, SessionState::Connected { epoch: None, .. })
        };
        if !still_missing {
            return;
        }

        self.log(
            LogLevel::Warn,
            "device is capturing without a known epoch; restarting capture",
        );
        match self
            .control
            .request_locked(&guard, &conn, RequestKind::Restart)
            .await
        {
            RequestResult::EpochStarted(epoch) => {
                if self.set_connected(generation, CaptureView::Running, Some(epoch)) {
                    self.receiver.start_epoch(epoch);
                    tracing::info!(epoch, generation, "reconciliation restart accepted");
                }
            }
            other => self.log(LogLevel::Warn, format!("restart failed: {other:?}")),
        }
    }

    /// The device reports `STOPPED` while we decode: stop following.
    pub(crate) async fn reconcile_stopped(&self, generation: u64) {
        let _guard = self.control.lock_state().await;

        let applies = {
            let session = lock(&self.session);
            session.generation == generation
                && matches!(
                    session.state,
                    SessionState::Connected { epoch: Some(_), .. }
                )
        };
        if applies {
            self.log(
                LogLevel::Warn,
                "device stopped capturing; stopping receiver",
            );
            self.receiver.stop();
            self.set_connected(generation, CaptureView::Stopped, None);
            lock(&self.session).resume.cancel();
        }
    }

    // ----- connection operations -------------------------------------------

    /// Connects to `device_id`: key handshake when `attempt` has a key, session
    /// handshake otherwise. `quiet` keeps the state `Offline` during
    /// automatic retries; `takeover` (the user's explicit choice, never an
    /// automatic one) ends another PC's connection. The caller holds the
    /// operation lock.
    pub(crate) async fn establish(
        self: &Arc<Self>,
        _op: &MutexGuard<'_, ()>,
        device_id: DeviceId,
        attempt: Attempt,
        quiet: bool,
        takeover: bool,
    ) -> Result<(), ClientError> {
        // Only one device is active; leave the current one first. DISCONNECT
        // stops its capture and frees it at once, also for the handshake below
        // when the same device is paired again.
        self.send_disconnect().await;
        self.teardown();

        let known = lock(&self.registry).get(&device_id).cloned();
        let credential = match (&attempt.key, &known) {
            (Some(key), _) => Credential::Key(key.clone()),
            (None, Some(known)) => Credential::Session {
                id: known.session_id,
                key: known.session_key.clone(),
            },
            (None, None) => return Err(ClientError::NotPaired),
        };

        // The stored choice for the device; the configuration only decides for a new one.
        let encrypt_data = attempt
            .encrypt_data
            .or(known.as_ref().map(|known| known.encrypt_data))
            .unwrap_or(self.config.encrypt_data);

        let pairing = attempt.key.is_some();
        if pairing {
            tracing::info!(device = %device_id.short(), "pairing started");
        }
        let hints: Vec<SocketAddr> = known.iter().filter_map(|k| k.last_addr).collect();

        if !quiet {
            let name = known
                .as_ref()
                .map(|k| k.name.clone())
                .or_else(|| self.discovery.get(&device_id).map(|d| d.name))
                .unwrap_or_default();
            {
                let mut session = lock(&self.session);
                session.active = Some(Active {
                    device_id,
                    name,
                    conn: None,
                });
                session.state = if pairing {
                    SessionState::Pairing
                } else {
                    SessionState::Connecting
                };
            }
            self.publish_all();
        }

        match self
            .handshake(device_id, credential, &hints, encrypt_data, takeover)
            .await
        {
            Ok((established, offer)) => {
                self.finish_connect(device_id, established, &offer, pairing, encrypt_data);

                Ok(())
            }
            Err(error) => {
                self.fail_connect(device_id, pairing, quiet, &error);

                Err(error)
            }
        }
    }

    /// Runs the handshake, refreshing the nonce when the C5 calls it stale.
    async fn handshake(
        &self,
        device_id: DeviceId,
        credential: Credential,
        hints: &[SocketAddr],
        encrypt_data: bool,
        takeover: bool,
    ) -> Result<(Established, DiscoveredDevice), ClientError> {
        let timing = &self.config.timing;
        let mut last_error = ClientError::Timeout;

        for attempt in 0..HANDSHAKE_TRIES {
            let offer = self
                .discovery
                .fresh_offer(
                    device_id,
                    ms(timing.nonce_max_age_ms),
                    ms(timing.discovery_wait_ms),
                    hints,
                )
                .await?;

            let params = HandshakeParams {
                server: offer.addr,
                device_id,
                c5_nonce: offer.nonce,
                credential: credential.clone(),
                data_port: self.receiver.local_port(),
                pc_name: self.config.pc_name.clone(),
                encrypt_data,
                takeover,
            };
            let outcome = self.control.handshake(params).await;

            // A nonce is good for one handshake whatever the answer was.
            self.discovery.spend_nonce(&device_id);

            match &outcome {
                Ok(established) => tracing::info!(
                    device = %device_id.short(),
                    server = %offer.addr,
                    conn = %format_args!("{:#010x}", established.connection.conn_id()),
                    attempt = attempt + 1,
                    "handshake accepted"
                ),
                Err(ClientError::Rejected { reason, text }) => tracing::info!(
                    device = %device_id.short(),
                    server = %offer.addr,
                    reason = reason.name(),
                    text = %text,
                    attempt = attempt + 1,
                    "handshake rejected"
                ),
                // Timeouts are logged where they happen, with the retransmissions.
                Err(_) => {}
            }

            match outcome {
                Ok(established) => return Ok((established, offer)),

                // Another PC holds the device; taking it over is the user's call.
                Err(ClientError::Rejected {
                    reason: ReasonCode::InUse,
                    text,
                }) => return Err(ClientError::InUse { holder: text }),

                // The nonce aged out at the C5: ask for a fresh one and retry.
                Err(
                    error @ ClientError::Rejected {
                        reason: ReasonCode::StaleNonce,
                        ..
                    },
                ) if attempt + 1 < HANDSHAKE_TRIES => {
                    last_error = error;
                }

                Err(error) => return Err(error),
            }
        }

        Err(last_error)
    }

    /// Records a successful handshake: registry, session state, receiver, pings.
    fn finish_connect(
        self: &Arc<Self>,
        device_id: DeviceId,
        established: Established,
        offer: &DiscoveredDevice,
        pairing: bool,
        encrypt_data: bool,
    ) {
        let server = established.connection.server();
        let (session_id, conn_id) = (established.session_id, established.connection.conn_id());

        // Statistics belong to one connection: the previous one (kept for
        // inspection until now) ends here, whichever device it was with.
        self.reset_stats();

        let device = KnownDevice {
            device_id,
            name: offer.name.clone(),
            session_id: established.session_id,
            session_key: established.session_key,
            last_addr: Some(server),
            last_seen_unix_ms: unix_ms(),
            auto_connect: lock(&self.registry)
                .get(&device_id)
                .is_none_or(|known| known.auto_connect),
            encrypt_data,
        };
        if let Err(error) = lock(&self.registry).upsert(device) {
            // The session works for this run; it just will not survive a restart.
            self.log(LogLevel::Warn, format!("cannot save the pairing: {error}"));
        }

        let (generation, back_online) = {
            let mut session = lock(&self.session);
            let back_online = matches!(session.state, SessionState::Offline);
            session.generation += 1;
            session.rtt_ms = None;
            session.needs_pairing.remove(&device_id);
            session.suppressed.remove(&device_id);
            session.encryption_refused.remove(&device_id);
            session.in_use.remove(&device_id);
            session.active = Some(Active {
                device_id,
                name: offer.name.clone(),
                conn: Some(Arc::clone(&established.connection)),
            });
            session.state = SessionState::Connected {
                capture: CaptureView::Stopped,
                epoch: None,
            };
            session.takeover_noted = false;
            session.resume.connected(device_id, Instant::now());

            (session.generation, back_online)
        };

        // The data key (if any) belongs to this connection alone.
        self.receiver.set_peer(
            Some(server.ip().to_canonical()),
            established.connection.data_key(),
        );

        let task = tokio::spawn(supervisor::ping_loop(
            Arc::clone(self),
            Arc::clone(&established.connection),
            generation,
        ));
        lock(&self.session).ping_task = Some(task);

        if pairing {
            tracing::info!(device = %device_id.short(), session = %session_id.short(), "pairing succeeded");
        }
        tracing::info!(
            device = %device_id.short(),
            name = %offer.name,
            addr = %server,
            conn = %format_args!("{conn_id:#010x}"),
            generation,
            "{}",
            if back_online { "device back online, connected" } else { "connected" }
        );
        self.emit(
            LogLevel::Info,
            format!("connected to {} at {server}", offer.name),
        );
        self.publish_all();

        // Which cameras are out is known before the first capture starts.
        let inner = Arc::clone(self);
        let task = tokio::spawn(async move { inner.refresh_cameras().await });
        lock(&self.tasks).push(task);
    }

    /// Zeroes the per-connection counters: the receiver's and the control
    /// session's. The receiver must be stopped, which `teardown` ensures.
    fn reset_stats(&self) {
        self.receiver.reset_stats();
        *lock(&self.rates) = RateState::default();

        let mut session = lock(&self.session);
        session.restarts = 0;
        session.last_restart_reason = None;
        session.rtt_ms = None;

        // The receiver's pipelines were just rebuilt without the mark.
        session.cameras_out = [None; CAMERAS];
        session.camera_events = [None; CAMERAS];
    }

    /// Records a failed handshake.
    fn fail_connect(&self, device_id: DeviceId, pairing: bool, quiet: bool, error: &ClientError) {
        self.log(LogLevel::Warn, format!("connection failed: {error}"));

        {
            let mut session = lock(&self.session);

            // The refusal is unauthenticated, so the stored session stays; the
            // UI just learns that the key is probably needed again.
            if !pairing
                && matches!(
                    error.reason(),
                    Some(ReasonCode::BadProof | ReasonCode::UnknownSession)
                )
            {
                session.needs_pairing.insert(device_id);
            }

            // Retrying cannot change the device's answer: the encryption policy
            // or encrypt_data has to change first. Reconnecting is left to the
            // user, whose explicit connect lifts this.
            if matches!(error, ClientError::EncryptionNotEnabled) {
                session.suppressed.insert(device_id);

                // A device being paired has nothing stored to change yet; its
                // key is needed again anyway, so the pairing form asks instead.
                if !pairing {
                    session.encryption_refused.insert(device_id);
                }
            }

            // The device list shows who holds it; automatic connection waits
            // until the device reports itself free.
            if let ClientError::InUse { holder } = error {
                session.in_use.insert(device_id, holder.clone());
            }

            // Nothing retries a refusal, so it must not read as a device being looked for.
            if !quiet || matches!(error, ClientError::EncryptionNotEnabled) {
                session.active = None;
                session.state = self.idle_state();
            }
        }

        self.publish_all();
    }

    /// Leaves the active device; the caller holds the operation lock.
    pub(crate) async fn disconnect_locked(&self, _op: &MutexGuard<'_, ()>) {
        let (conn, device_id) = {
            let session = lock(&self.session);
            let live = matches!(
                session.state,
                SessionState::Connected { .. } | SessionState::Recovering { .. }
            );

            (
                session
                    .active
                    .as_ref()
                    .and_then(|a| a.conn.clone())
                    .filter(|_| live),
                session.active.as_ref().map(|a| a.device_id),
            )
        };

        // DISCONNECT frees the device at once and stops its capture; without
        // it the C5 waits 5 s for pings that no longer come.
        if let Some(conn) = conn {
            self.disconnect_connection(&conn).await;
        }

        self.teardown();

        {
            let mut session = lock(&self.session);
            if let Some(id) = device_id {
                session.suppressed.insert(id);
            }
            session.active = None;
            session.rtt_ms = None;
            session.state = self.idle_state();
            session.resume.cancel();
        }

        match device_id {
            Some(id) => tracing::info!(device = %id.short(), "disconnected on request"),
            None => tracing::info!("disconnect requested, nothing was connected"),
        }
        self.emit(LogLevel::Info, "disconnected".to_owned());
        self.publish_all();
    }

    /// Sends `DISCONNECT` on `conn` and waits briefly for its `ACK`. It takes
    /// no state lock: the C5 answers it even while a change is pending, and
    /// waiting for that change could use up the whole wait.
    async fn disconnect_connection(&self, conn: &Arc<Connection>) {
        let request = self.control.request(conn, RequestKind::Disconnect);
        let acknowledged = matches!(
            tokio::time::timeout(DISCONNECT_WAIT, request).await,
            Ok(RequestResult::Ack(_))
        );
        tracing::info!(
            conn = %format_args!("{:#010x}", conn.conn_id()),
            acknowledged,
            "DISCONNECT sent"
        );
    }

    /// Ends a live connection with `DISCONNECT`, before the client connects to
    /// another device or shuts down.
    pub(crate) async fn send_disconnect(&self) {
        let conn = {
            let session = lock(&self.session);
            let live = matches!(
                session.state,
                SessionState::Connected { .. } | SessionState::Recovering { .. }
            );

            session
                .active
                .as_ref()
                .and_then(|a| a.conn.clone())
                .filter(|_| live)
        };

        if let Some(conn) = conn {
            self.disconnect_connection(&conn).await;
        }
    }

    // ----- device requests ---------------------------------------------------

    /// Sends a request that answers with `ACK` and returns the result bytes.
    ///
    /// A state-changing kind takes the control client's state lock, like
    /// `START` and `STOP`, so only one is outstanding and the C5 never answers
    /// `BUSY`; the request is dropped if the connection changed while waiting.
    async fn request_ack(&self, kind: RequestKind) -> Result<Acked, ClientError> {
        let (conn, generation) = self.require_connection(true)?;
        let bytes = self.request_ack_on(&conn, kind).await?;

        Ok(Acked {
            bytes,
            conn,
            generation,
        })
    }

    /// Like [`request_ack`](Self::request_ack), but only on `conn`: once that
    /// connection has ended this fails with [`ClientError::Disconnected`], and
    /// the device connected by then is not asked instead.
    async fn request_ack_on(
        &self,
        conn: &Arc<Connection>,
        kind: RequestKind,
    ) -> Result<Vec<u8>, ClientError> {
        // The control client takes the state lock where the kind needs it, and
        // refuses a connection that is no longer the current one.
        match self.control.request(conn, kind).await {
            RequestResult::Ack(bytes) => Ok(bytes),
            other => Err(request_error(other)),
        }
    }

    /// Applies what an acknowledged `DEVICE_ACTION` does to the session.
    fn apply_action(&self, action: &DeviceAction, generation: u64) {
        match action {
            // The C5 restarts right after its answer and the connection ends
            // unannounced. Going offline now makes the automatic connection
            // reconnect when the device announces itself again, instead of
            // waiting for three missed pings.
            DeviceAction::Reboot => self.go_offline(generation, "device is restarting; offline"),
            DeviceAction::EnterSetup => {
                self.go_offline(generation, "device is restarting into setup mode; offline");
            }
            DeviceAction::FactoryReset { .. } => {
                self.go_offline(generation, "device was reset to factory settings; offline");
            }

            // The AG32 reset stops capture. A plaintext connection stays; an
            // encrypted one ends right after the ACK, because the new AG32
            // boot repeats its epochs under the connection's data key.
            DeviceAction::RebootAg32 => {
                self.receiver.stop();
                lock(&self.session).resume.cancel();

                let encrypted = lock(&self.session)
                    .active
                    .as_ref()
                    .and_then(|a| a.conn.as_ref())
                    .is_some_and(|conn| conn.is_encrypted());
                if encrypted {
                    self.go_offline(
                        generation,
                        "AG32 rebooting; the device ends encrypted connections for it; offline",
                    );
                } else {
                    self.set_connected(generation, CaptureView::Stopped, None);
                }
            }

            // A test fault crashes the C5 200 ms after its answer.
            DeviceAction::TestFault(_) => {
                self.go_offline(
                    generation,
                    "device is crashing on purpose (test fault); offline",
                );
            }

            DeviceAction::ListSessions { .. }
            | DeviceAction::RevokeSession(_)
            | DeviceAction::LogDelivered { .. }
            | DeviceAction::RecordNextBoot { .. }
            | DeviceAction::ClearLogs { .. }
            | DeviceAction::Other { .. } => {}
        }
    }

    // ----- unsolicited messages ------------------------------------------------

    /// Handles a verified `LOG`, `EVENT` or `LOG_DATA` of the current connection.
    pub(crate) fn on_unsolicited(self: &Arc<Self>, message: Unsolicited) {
        match message {
            Unsolicited::Log(part) => {
                // A long line comes in parts; only whole lines are logged.
                let lines = lock(&self.device_logs)
                    .for_connection(part.conn_id)
                    .joiner
                    .add(part);
                for line in &lines {
                    self.on_device_log(line);
                }
            }
            Unsolicited::Event { conn_id, event } => self.on_event(conn_id, &event),
            Unsolicited::LogData { conn_id, chunk } => self.on_log_data(conn_id, chunk),
        }
    }

    /// Collects a pushed stored-log chunk; an area whose last chunk arrived is
    /// completed, saved and confirmed by a task of its own.
    fn on_log_data(self: &Arc<Self>, conn_id: u32, chunk: LogChunk) {
        // The connection has ended since; the device pushes the area again.
        let current = self.control.connection();
        let Some(conn) = current.filter(|conn| conn.conn_id() == conn_id) else {
            return;
        };

        let (area, generation) = (chunk.area, chunk.generation);
        let (finished, first) = lock(&self.device_logs)
            .for_connection(conn_id)
            .pushed
            .add(chunk);

        if first {
            tracing::info!(target: "device", area = area.name(), generation, "stored log push started");
        }
        if let Some((key, pushed)) = finished {
            let inner = Arc::clone(self);
            let task =
                tokio::spawn(async move { inner.complete_pushed_area(&conn, key, pushed).await });
            lock(&self.tasks).push(task);
        }
    }

    /// Reads the chunks of a pushed area that got lost, saves the area as a
    /// `.bin` record stream and a `.txt` rendering, and confirms it with
    /// `LOG_DELIVERED` once it is whole.
    ///
    /// Everything happens on `conn`, which pushed the area: the user may switch
    /// to another device meanwhile, and that one has logs of its own.
    async fn complete_pushed_area(
        &self,
        conn: &Arc<Connection>,
        key: AreaKey,
        mut pushed: PushedArea,
    ) {
        let (area, generation) = key;
        let mut stream = Vec::new();
        let mut reread = 0u32;

        // Join from offset 0; every gap is read again with LOG_READ.
        let complete = loop {
            let offset = stored_logs::join_chunks(&pushed, &mut stream);
            if offset >= pushed.total {
                break true;
            }

            let read = RequestKind::LogRead(LogRead {
                area,
                generation,
                offset,
            });
            let chunk = match self.request_ack_on(conn, read).await {
                Ok(bytes) => decoded("LOG_READ", LogChunk::decode(&bytes)),
                Err(error) => Err(error),
            };
            match chunk {
                // The C5 still holds the bytes: fill the gap and go on.
                Ok(chunk) if chunk.offset == offset && !chunk.data.is_empty() => {
                    pushed.chunks.insert(offset, chunk.data);
                    reread += 1;
                }
                Ok(_) => break false,
                Err(error) => {
                    tracing::warn!(target: "device", area = area.name(), generation, %error, "stored log incomplete");
                    break false;
                }
            }
        };

        // Small files, written off the async threads.
        let dir = stored_logs::device_dir(&self.config.state_dir, conn.device_id());
        let stem = stored_logs::file_stem(area, generation);
        let text = stored_logs::render(&stream, stored_logs::boot_of(area, generation));
        let bytes = stream.len();
        let saved = tokio::task::spawn_blocking(move || -> std::io::Result<std::path::PathBuf> {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join(format!("{stem}.bin")), &stream)?;
            let path = dir.join(format!("{stem}.txt"));
            std::fs::write(&path, text)?;
            Ok(path)
        })
        .await;
        let path = match saved {
            Ok(Ok(path)) => path,
            Ok(Err(error)) => {
                self.emit(
                    LogLevel::Warn,
                    format!("could not save the {} log: {error}", area.name()),
                );
                return;
            }
            Err(_) => return,
        };

        // Only a whole area is confirmed; an incomplete one is pushed again.
        if !complete {
            self.emit(
                LogLevel::Warn,
                format!(
                    "{} log #{generation} is incomplete; kept as {}",
                    area.name(),
                    path.display()
                ),
            );
            return;
        }
        let delivered = DeviceAction::LogDelivered { area, generation };
        if let Err(error) = self
            .request_ack_on(conn, RequestKind::DeviceAction(delivered))
            .await
        {
            tracing::warn!(target: "device", area = area.name(), generation, %error, "LOG_DELIVERED failed");
        }

        let reread = if reread > 0 {
            format!(", {reread} lost chunks read again")
        } else {
            String::new()
        };
        self.emit(
            LogLevel::Info,
            format!(
                "saved the device's {} log #{generation} ({bytes} bytes{reread}) as {}",
                area.name(),
                path.display()
            ),
        );
    }

    /// Forwards a device log line to `tracing` (target `device`) and to the UI log.
    fn on_device_log(&self, line: &JoinedLine) {
        let (source, text) = (line.source.name(), line.text.as_str());
        let (uptime_ms, dropped) = (line.uptime_ms, line.dropped);

        // The macros need a literal level, so the mapping is spelled out.
        let level = match line.level {
            DeviceLevel::Error => {
                tracing::error!(target: "device", source, uptime_ms, dropped, "{text}");
                LogLevel::Error
            }
            DeviceLevel::Warning => {
                tracing::warn!(target: "device", source, uptime_ms, dropped, "{text}");
                LogLevel::Warn
            }
            DeviceLevel::Info => {
                tracing::info!(target: "device", source, uptime_ms, dropped, "{text}");
                LogLevel::Info
            }
            // The UI has no debug level; the lines were requested from the
            // device on purpose, so they are shown as information.
            DeviceLevel::Debug => {
                tracing::debug!(target: "device", source, uptime_ms, dropped, "{text}");
                LogLevel::Info
            }
        };

        let lost = if dropped > 0 {
            format!(" ({dropped} earlier lines dropped)")
        } else {
            String::new()
        };
        let cut = if line.incomplete { " [incomplete]" } else { "" };
        self.emit(level, format!("[{source}] {text}{lost}{cut}"));
    }

    /// Applies an `EVENT` of the connection `conn_id`.
    fn on_event(&self, conn_id: u32, event: &Event) {
        tracing::info!(target: "device", event = event.name(), ?event, "device event");

        // The generation of the connection the event belongs to; an event that
        // raced a reconnect is stale.
        let generation = {
            let session = lock(&self.session);
            let current = session
                .active
                .as_ref()
                .and_then(|a| a.conn.as_ref())
                .is_some_and(|conn| conn.conn_id() == conn_id);

            current.then_some(session.generation)
        };
        let Some(generation) = generation else { return };

        match event {
            // Capture changed without a request of ours: show it like a PONG
            // would. The ping loop reconciles the epoch if the state persists.
            Event::CaptureState { state, .. } => {
                self.apply_capture_state(generation, *state, None);
            }

            Event::Ag32Rebooted {
                boot_id,
                reset_cause,
            } => {
                self.log(
                    LogLevel::Warn,
                    format!("AG32 rebooted (boot id {boot_id:#010x}, reset cause {reset_cause})"),
                );

                // Its cameras are brought up again; the next start reads them.
                self.forget_cameras_out(generation);
                let _ = self
                    .events
                    .send(ClientEvent::Device(DeviceEvent::Ag32Rebooted));
            }

            Event::ConfigChanged { domain } => {
                let _ = self
                    .events
                    .send(ClientEvent::Device(DeviceEvent::ConfigChanged {
                        domain: *domain,
                    }));
            }

            // The AG32 leaves a faulted camera out of capture, so its stream
            // is silent by design and must not count as a stall.
            Event::CameraFault { camera, fault } => self.camera_left_out(
                generation,
                usize::from(*camera),
                LeftOutReason::from_fault(*fault),
                &format!("{} (fault {fault})", camera_fault_name(*fault)),
            ),

            // The AG32 sets a silent camera up again by itself, while the
            // others go on; it joins the running epoch when it is back.
            Event::CameraReconnect { camera, state: 0 } => {
                self.camera_back(generation, usize::from(*camera));
            }
            Event::CameraReconnect { camera, .. } => self.camera_left_out(
                generation,
                usize::from(*camera),
                LeftOutReason::Reconnecting,
                "",
            ),

            // The AG32 widened a camera's blanking to keep its timing safe; the
            // camera stays in capture, so this is news, not a fault.
            Event::CameraTimingMargin {
                camera,
                hblank,
                steps,
            } if usize::from(*camera) < CAMERAS => {
                self.log(
                    LogLevel::Warn,
                    format!(
                        "camera {camera} needed more timing margin: horizontal blanking now \
                         {hblank} (step {steps}); its frame rate may be lower"
                    ),
                );
                let _ = self
                    .events
                    .send(ClientEvent::Device(DeviceEvent::CameraTimingMargin {
                        camera: *camera,
                        hblank: *hblank,
                        steps: *steps,
                    }));
            }

            Event::UpdateProgress(status) => {
                lock(&self.session).latest_update = Some(status.clone());
            }

            // Only the current connection gets here, so a notice for one this
            // client already gave up (its own, before a reconnect) is ignored.
            Event::ConnectionEnding { reason, pc_name } => match EndingReason::from_wire(*reason) {
                EndingReason::TakenOver => self.taken_over(generation, Some(pc_name.clone())),
                EndingReason::Replaced => self.taken_over(generation, None),
                EndingReason::Restart => self.go_offline(generation, "device restarting; offline"),
                EndingReason::Rekey => {
                    self.reconnect_soon(generation, "device ended the encrypted connection")
                }
                EndingReason::Idle => {
                    self.reconnect_soon(generation, "device timed the connection out")
                }
            },

            Event::EncryptionPolicy { previous, new } => self.log(
                LogLevel::Warn,
                format!(
                    "device data encryption policy changed from {} to {}",
                    policy_name(*previous),
                    policy_name(*new)
                ),
            ),

            // Faults and unknown events are in the log above.
            _ => {}
        }
    }

    // ----- cameras -----------------------------------------------------------

    /// Records that an event told that the device leaves `camera` out of
    /// capture, and warns if that is news. `generation` is the connection the
    /// event belongs to; one of an older connection is dropped. The event's
    /// reason replaces the generic one a `STATUS` may have given first.
    fn camera_left_out(&self, generation: u64, camera: usize, reason: LeftOutReason, why: &str) {
        if camera >= CAMERAS {
            return;
        }

        let before = {
            let mut session = lock(&self.session);
            if session.generation != generation {
                return;
            }

            session.camera_events[camera] = Some(Instant::now());
            let before = session.cameras_out[camera].replace(reason);
            if before.is_none() {
                // Sent under the lock, so masks reach the receiver in order.
                self.receiver.set_excluded(out_mask(&session.cameras_out));
            }

            before
        };

        self.log_left_out(camera, before, reason, why);
    }

    /// Warns that `camera` is out of capture, unless `before` said the same: a
    /// failed reconnection is news after "reconnecting", another reason for
    /// the same fault is not.
    fn log_left_out(
        &self,
        camera: usize,
        before: Option<LeftOutReason>,
        reason: LeftOutReason,
        why: &str,
    ) {
        let reconnecting = reason == LeftOutReason::Reconnecting;
        if before.is_some_and(|b| (b == LeftOutReason::Reconnecting) == reconnecting) {
            return;
        }

        self.log(
            LogLevel::Warn,
            if reconnecting {
                format!("camera {camera} sends no data; the device is reconnecting it")
            } else {
                format!("camera {camera} left out of capture: {why}")
            },
        );
    }

    /// Records that an event told that `camera` delivers data again. It joined
    /// the running epoch, so its silence counts from now on.
    fn camera_back(&self, generation: u64, camera: usize) {
        if camera >= CAMERAS {
            return;
        }

        {
            let mut session = lock(&self.session);
            if session.generation != generation {
                return;
            }

            session.camera_events[camera] = Some(Instant::now());
            if session.cameras_out[camera].take().is_none() {
                return;
            }
            self.receiver.set_excluded(out_mask(&session.cameras_out));
        }

        self.log(LogLevel::Info, format!("camera {camera} is back"));
    }

    /// Applies the camera bytes of a `STATUS`: a camera that is faulted or not
    /// configured is left out of capture, the way the AG32 decides it.
    ///
    /// The C5 answers from its last AG32 status, so an answer may predate an
    /// event that already told about a camera: that camera keeps what the event
    /// said for [`CAMERA_EVENT_WINS`].
    pub(crate) fn apply_camera_status(&self, generation: u64, cameras: [u8; CAMERAS]) {
        // All zero means the C5 has no AG32 status yet, not three dead cameras.
        if cameras == [0; CAMERAS] {
            return;
        }

        let mut changes = Vec::new();
        {
            let mut session = lock(&self.session);
            if session.generation != generation {
                return;
            }

            let before = session.cameras_out;

            for (camera, status) in cameras.into_iter().enumerate() {
                if session.camera_events[camera].is_some_and(|at| at.elapsed() < CAMERA_EVENT_WINS)
                {
                    continue;
                }

                let after = LeftOutReason::from_status(status)
                    .map(|reason| LeftOutReason::after_status(before[camera], reason));
                session.cameras_out[camera] = after;
                changes.push((camera, before[camera], after));
            }

            if out_mask(&session.cameras_out) != out_mask(&before) {
                self.receiver.set_excluded(out_mask(&session.cameras_out));
            }
        }

        for (camera, before, after) in changes {
            match after {
                Some(reason) => self.log_left_out(camera, before, reason, &reason.to_string()),
                None if before.is_some() => {
                    self.log(LogLevel::Info, format!("camera {camera} is back"));
                }
                None => {}
            }
        }
    }

    /// Whether the connection `generation` knows of a camera left out.
    pub(crate) fn any_camera_out(&self, generation: u64) -> bool {
        let session = lock(&self.session);
        session.generation == generation && session.cameras_out != [None; CAMERAS]
    }

    /// Forgets which cameras are left out, for the connection `generation`.
    fn forget_cameras_out(&self, generation: u64) {
        let mut session = lock(&self.session);
        if session.generation != generation {
            return;
        }

        session.camera_events = [None; CAMERAS];
        if session.cameras_out != [None; CAMERAS] {
            session.cameras_out = [None; CAMERAS];
            self.receiver.set_excluded(out_mask(&session.cameras_out));
        }
    }

    /// Reads `STATUS` and applies its camera bytes. Best effort: without an
    /// answer the earlier knowledge stays, and the device decides anyway.
    pub(crate) async fn refresh_cameras(&self) {
        match self.request_ack(RequestKind::Status).await {
            Ok(acked) => match StatusResult::decode(&acked.bytes) {
                Ok(status) => self.apply_camera_status(acked.generation, status.cameras),
                Err(error) => tracing::debug!(%error, "STATUS answer not usable for the cameras"),
            },
            Err(error) => tracing::debug!(%error, "STATUS for the cameras failed"),
        }
    }

    // ----- capture ---------------------------------------------------------

    /// Sends `START`, `STOP` or `RESTART` and applies the answer.
    ///
    /// Returns the new epoch for `START` and `RESTART`, and 0 for `STOP`.
    async fn change_capture(&self, kind: RequestKind) -> Result<u16, ClientError> {
        let (conn, generation) = self.require_connection(true)?;

        // The device leaves out the cameras it knows to be unusable; learn
        // which ones before records start to flow.
        if !matches!(kind, RequestKind::Stop) {
            self.refresh_cameras().await;
        }

        // One state change at a time; the state may move while we wait.
        let guard = self.control.lock_state().await;
        if lock(&self.session).generation != generation {
            return Err(ClientError::Disconnected);
        }

        self.change_capture_locked(&guard, &conn, generation, kind)
            .await
    }

    /// [`change_capture`](Self::change_capture) for a caller that already holds
    /// the state lock.
    async fn change_capture_locked(
        &self,
        guard: &StateGuard<'_>,
        conn: &Arc<Connection>,
        generation: u64,
        kind: RequestKind,
    ) -> Result<u16, ClientError> {
        let name = match kind {
            RequestKind::Start => "START",
            RequestKind::Stop => "STOP",
            _ => "RESTART",
        };
        tracing::info!(request = name, generation, "capture change requested");

        let result = self.control.request_locked(guard, conn, kind.clone()).await;

        // Apply the answer before releasing the lock, so no other capture
        // change can interleave with it.
        match (kind, result) {
            (RequestKind::Stop, RequestResult::Ack(_)) => {
                self.receiver.stop();
                self.set_connected(generation, CaptureView::Stopped, None);
                tracing::info!(generation, "capture stopped");

                Ok(0)
            }

            (RequestKind::Start | RequestKind::Restart, RequestResult::EpochStarted(epoch)) => {
                if self.set_connected(generation, CaptureView::Running, Some(epoch)) {
                    self.receiver.start_epoch(epoch);
                    tracing::info!(
                        request = name,
                        epoch,
                        generation,
                        "EPOCH_STARTED, receiver follows the new epoch"
                    );
                }

                Ok(epoch)
            }

            (_, other) => Err(request_error(other)),
        }
    }

    /// Starts capture again after the device lost its power for a moment.
    async fn resume_capture(&self) -> Result<Option<u16>, ClientError> {
        if !lock(&self.session).resume.is_pending() {
            return Ok(None);
        }

        let acked = self.request_ack(RequestKind::DeviceInfo).await?;
        let info = decoded("DEVICE_INFO", DeviceInfo::decode(&acked.bytes))?;

        let check = {
            let mut session = lock(&self.session);
            if session.generation != acked.generation {
                return Err(ClientError::Disconnected);
            }

            session.resume.check(
                Duration::from_secs(info.uptime_s.into()),
                ms(self.config.timing.resume_max_off_ms),
                Instant::now(),
            )
        };
        let off = match check {
            Some(LossCheck::Interrupted(off)) => off,

            Some(LossCheck::SwitchedOff(off)) => {
                self.log(
                    LogLevel::Info,
                    format!(
                        "device was off for about {} s; capture stays stopped",
                        off.as_secs()
                    ),
                );
                return Ok(None);
            }
            Some(LossCheck::TooOften) => {
                self.log(
                    LogLevel::Warn,
                    "device keeps losing power during capture; capture stays stopped",
                );
                return Ok(None);
            }
            Some(LossCheck::NotRestarted) | None => return Ok(None),
        };

        self.refresh_cameras().await;
        let guard = self.control.lock_state().await;

        // The user may have started capture while we waited for the lock.
        let still_stopped = {
            let session = lock(&self.session);
            session.generation == acked.generation
                && matches!(session.state, SessionState::Connected { epoch: None, .. })
        };
        if !still_stopped {
            return Ok(None);
        }

        let epoch = self
            .change_capture_locked(&guard, &acked.conn, acked.generation, RequestKind::Start)
            .await?;
        lock(&self.session).resume.resumed(Instant::now());
        self.log(
            LogLevel::Info,
            format!(
                "device lost power for about {} s; capture goes on",
                off.as_secs()
            ),
        );

        Ok(Some(epoch))
    }

    /// Runs a capture `SET` between a `STOP` and a `START`, holding the state
    /// lock so no other capture change can interleave.
    async fn set_restarting(&self, request: Configure) -> Result<RestartOutcome, ClientError> {
        let (conn, generation) = self.require_connection(false)?;

        let is_running = || {
            matches!(
                lock(&self.session).state,
                SessionState::Connected {
                    capture: CaptureView::Running,
                    ..
                }
            )
        };

        // Asked before the lock, like any start: the device leaves out the
        // cameras it knows to be unusable.
        if is_running() {
            self.refresh_cameras().await;
        }

        let guard = self.control.lock_state().await;
        if lock(&self.session).generation != generation {
            return Err(ClientError::Disconnected);
        }

        // Read under the lock: capture may have changed while waiting for it.
        let running = is_running();

        if running {
            self.change_capture_locked(&guard, &conn, generation, RequestKind::Stop)
                .await?;
        }

        let set = match self
            .control
            .request_locked(&guard, &conn, RequestKind::ConfigureCapture(request))
            .await
        {
            RequestResult::Ack(bytes) => decoded("CONFIGURE_CAPTURE", Configure::decode(&bytes)),
            other => Err(request_error(other)),
        };

        // A refused SET changed nothing, and the user still wants capture.
        let restart = if running {
            Some(
                self.change_capture_locked(&guard, &conn, generation, RequestKind::Start)
                    .await,
            )
        } else {
            None
        };

        Ok(RestartOutcome { set, restart })
    }

    /// Takes the device name from a configure reply, for this run and the
    /// registry. A connected device announces no new name, and another PC may
    /// have changed it too.
    fn adopt_device_name(&self, reply: &Configure) {
        let Some(name) = reply.entries.iter().find_map(|entry| match entry {
            ConfigEntry::Text { param, value } if *param == device_param::DEVICE_NAME => {
                Some(value)
            }
            _ => None,
        }) else {
            return;
        };

        let device_id = {
            let mut session = lock(&self.session);
            let Some(active) = session.active.as_mut() else {
                return;
            };

            if active.name == *name {
                return;
            }
            active.name.clone_from(name);

            active.device_id
        };

        self.discovery.rename(&device_id, name);

        {
            let mut registry = lock(&self.registry);
            let known = registry.get(&device_id).cloned();

            if let Some(mut known) = known {
                known.name.clone_from(name);

                if let Err(error) = registry.upsert(known) {
                    tracing::warn!(%error, "cannot save the new device name");
                }
            }
        }

        self.publish_all();
    }

    // ----- shutdown ----------------------------------------------------------

    /// Signals shutdown, aborts the tasks and releases the sockets.
    fn stop_everything(&self) {
        // `shutdown` and `Drop` both come here; log the first one.
        if !self.stopping.swap(true, Ordering::Relaxed) {
            tracing::info!("client shutting down");
        }

        self.shutdown.fire();

        if let Some(task) = lock(&self.session).ping_task.take() {
            task.abort();
        }
        for task in lock(&self.tasks).iter() {
            task.abort();
        }

        self.control.close();
        self.receiver.shutdown();
    }
}
