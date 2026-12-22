//! Handlers of the verified session requests (see the parent module for the
//! decisions that apply to all of them).

use std::time::{Duration, Instant};

use protocol::{
    CAMERA_CONFIGURED, CAMERA_FAULT, CAMERA_PRESENT, CAMERA_RECONNECTING, CONFIRM_VALUE,
    CaptureState, Configure, ControlType, DeviceAction, DeviceInfo, EndingReason, Event,
    LOG_RECORDING_ARMED, LogArea, LogChunk, LogLevel, LogRead, LogSource, ReasonCode, RequestKind,
    S2C, SessionEntry, SessionId, SessionPage, StatusResult, UpdateBegin,
};

use super::{
    CameraState, FAULT_NO_FRAMES, FAULT_NOT_FOUND, NO_FRAMES_DELAY, Pending, PendingRestart,
    RESTART_DELAY, Server, nack, next_epoch, random_u32,
};
use crate::config::CameraBehavior;
use crate::params::{Domain, NO_DETAIL};
use crate::shared::lock;
use crate::update::MAX_IMAGE_BYTES;

/// The boot number the simulator reports: it never restarts its logs.
const SIM_BOOT_NUMBER: u32 = 1;

/// AG32 identity reported by `DEVICE_INFO`.
const AG32_IDENTITY: &str = "sim-ag32.00000000";

/// `esp_reset_reason_t` of a power-on reset.
const RESET_POWER_ON: u8 = 1;

/// AG32 `UART` control version.
const UART_VERSION: u8 = 2;

/// Bitstream hash prefix reported by `DEVICE_INFO`.
const BITSTREAM_PREFIX: [u8; 8] = [0x5A; 8];

/// Free heap reported by `STATUS`, bytes.
const MIN_FREE_HEAP: u32 = 200_000;

/// Wi-Fi values reported by `STATUS`.
const RSSI_DBM: i8 = -50;
const WIFI_CHANNEL: u8 = 36;
const PHY_HE20: u8 = 4;

impl Server {
    /// Capture state and epoch right now.
    fn capture(&self) -> (CaptureState, u16) {
        let stats = lock(&self.shared.stats);

        (stats.capture_state, stats.epoch)
    }

    /// Id of the active connection (0 if none, which no request can see).
    fn conn_id(&self) -> u32 {
        self.conn.as_ref().map_or(0, |conn| conn.id)
    }

    /// Answers `request` with an `ACK` carrying `result`.
    fn ack(&mut self, txid: u32, request: ControlType, result: Vec<u8>) {
        let conn_id = self.conn_id();

        self.reply_session(
            txid,
            &S2C::Ack {
                conn_id,
                request_type: request,
                result,
            },
        );
    }

    /// Answers `request` with a `NACK` that names no configure entry.
    fn refuse(&mut self, txid: u32, request: ControlType, reason: ReasonCode, text: &str) {
        self.refuse_at(txid, request, reason, NO_DETAIL, text);
    }

    /// Answers `request` with a `NACK` carrying `detail`.
    fn refuse_at(
        &mut self,
        txid: u32,
        request: ControlType,
        reason: ReasonCode,
        detail: u8,
        text: &str,
    ) {
        let message = nack(self.conn_id(), request, reason, detail, text);

        self.reply_session(txid, &message);
    }

    /// Executes a new, verified request.
    pub(super) fn handle_request(&mut self, txid: u32, kind: RequestKind, now: Instant) {
        let busy = self.conn.as_ref().is_some_and(|c| c.pending.is_some());
        self.shared.stat(|s| s.requests_handled += 1);

        // One state change at a time; the others are answered meanwhile.
        let request = kind.control_type();
        if busy && kind.is_state_changing() {
            self.refuse(txid, request, ReasonCode::Busy, "another change is pending");
            return;
        }

        match kind {
            RequestKind::Ping => {
                let (capture_state, epoch) = self.capture();
                let conn_id = self.conn_id();

                self.reply_session(
                    txid,
                    &S2C::Pong {
                        conn_id,
                        capture_state,
                        epoch,
                    },
                );
            }
            RequestKind::Status => self.on_status(txid),
            RequestKind::ConfigureCapture(configure) => {
                self.on_configure(txid, Domain::Capture, &configure);
            }
            RequestKind::ConfigureDevice(configure) => {
                self.on_configure(txid, Domain::Device, &configure);
            }
            RequestKind::Start | RequestKind::Stop | RequestKind::Restart => {
                // A new image on trial does not allow capture changes except STOP.
                if request != ControlType::StopCapture && self.update.self_test_running() {
                    self.refuse(
                        txid,
                        request,
                        ReasonCode::UpdateActive,
                        "update self-test running",
                    );
                } else {
                    self.begin_change(txid, request, now);
                }
            }
            RequestKind::DeviceInfo => self.on_device_info(txid),
            RequestKind::LogRead(read) => self.on_log_read(txid, read),
            // Never refused with BUSY (it is not state-changing), so a PC can
            // always leave. A pending change dies with the connection, so its
            // answer is never sent into a later one.
            RequestKind::Disconnect => {
                self.ack(txid, request, Vec::new());
                self.end_connection("the PC disconnected", now, None);
            }
            RequestKind::DeviceAction(action) => self.on_device_action(txid, action, now),
            RequestKind::UpdateBegin(begin) => self.on_update_begin(txid, &begin),
            RequestKind::UpdateStatus => match self.update.status().encode() {
                Ok(result) => self.ack(txid, ControlType::UpdateStatus, result),
                Err(_) => self.refuse(
                    txid,
                    ControlType::UpdateStatus,
                    ReasonCode::Failed,
                    "status does not fit",
                ),
            },
        }
    }

    // -----------------------------------------------------------------
    // STATUS, DEVICE_INFO

    /// `STATUS`: the 62-byte result with the values the simulator knows.
    fn on_status(&mut self, txid: u32) {
        let (capture_state, capture_epoch) = self.capture();
        let sent: u64 = lock(&self.shared.stats).records_sent.iter().sum();
        let forwarded = u32::try_from(sent.saturating_sub(self.run_baseline)).unwrap_or(u32::MAX);
        let data_flags = self.conn.as_ref().map_or(0, |conn| conn.data_flags);

        let status = StatusResult {
            capture_state,
            capture_epoch,
            data_flags,
            forwarded,
            dropped: 0,
            send_retries: 0,
            ready_low: 0,
            uart_errors: 0,
            ag32_records_sent: 0,
            ag32_spi_errors: 0,
            ag32_source_overruns: 0,
            ag32_queue_overruns: 0,
            ag32_crc_errors: 0,
            ag32_dma_errors: 0,
            ag32_control_errors: 0,
            cameras: self.camera_status(),
            rssi_dbm: RSSI_DBM,
            channel: WIFI_CHANNEL,
            phy: PHY_HE20,
            min_free_heap: MIN_FREE_HEAP,
        };

        self.ack(txid, ControlType::Status, status.encode());
    }

    /// The camera bytes of `STATUS`, as the AG32 reports them.
    fn camera_status(&self) -> [u8; 3] {
        self.camera_states.map(|state| match state {
            CameraState::InUse { .. } => CAMERA_PRESENT | CAMERA_CONFIGURED,
            CameraState::Reconnecting { .. } => CAMERA_PRESENT | CAMERA_RECONNECTING,
            CameraState::Faulted {
                code: FAULT_NOT_FOUND,
            } => CAMERA_FAULT | (FAULT_NOT_FOUND << 4),
            CameraState::Faulted { code } => CAMERA_PRESENT | CAMERA_FAULT | (code << 4),
        })
    }

    /// The AG32 watches the cameras during capture: a silent one is left out
    /// and set up again, faulted when that fails for too long, and taken back
    /// into the running epoch as soon as it works again.
    pub(super) fn check_cameras(&mut self, now: Instant) {
        let running = self.shared.is_running();
        let cameras = *lock(&self.shared.cameras);

        for (camera, behavior) in cameras.into_iter().enumerate() {
            let works = behavior == CameraBehavior::Working;

            match self.camera_states[camera] {
                // Never set up: faulted from the boot on, and no news.
                CameraState::InUse { .. } if behavior == CameraBehavior::BringUpFailed => {
                    self.set_camera_state(
                        camera,
                        CameraState::Faulted {
                            code: FAULT_NOT_FOUND,
                        },
                    );
                }

                CameraState::InUse { silent } => {
                    let silent = (running && !works).then(|| silent.unwrap_or(now));

                    if silent.is_some_and(|since| now >= since + NO_FRAMES_DELAY) {
                        self.set_camera_state(camera, CameraState::Reconnecting { since: now });
                        self.shared
                            .log(&format!("camera {camera} sends no data; reconnecting"));
                        self.send_event(Event::CameraReconnect {
                            camera: camera as u8,
                            state: 1,
                        });
                    } else {
                        self.camera_states[camera] = CameraState::InUse { silent };
                    }
                }

                // A camera only shows that it works while capture runs.
                CameraState::Reconnecting { .. } | CameraState::Faulted { .. }
                    if works && running =>
                {
                    self.set_camera_state(camera, CameraState::InUse { silent: None });
                    self.shared.log(&format!("camera {camera} is back"));
                    self.send_event(Event::CameraReconnect {
                        camera: camera as u8,
                        state: 0,
                    });
                }

                CameraState::Reconnecting { since }
                    if !works && now >= since + self.reconnect_time =>
                {
                    self.set_camera_state(
                        camera,
                        CameraState::Faulted {
                            code: FAULT_NO_FRAMES,
                        },
                    );
                    self.shared
                        .log(&format!("camera {camera} could not be reconnected"));
                    self.send_event(Event::CameraFault {
                        camera: camera as u8,
                        fault: FAULT_NO_FRAMES,
                    });
                }

                CameraState::Reconnecting { .. } | CameraState::Faulted { .. } => {}
            }
        }
    }

    /// Changes what the AG32 thinks of a camera, which decides whether its
    /// stream runs.
    fn set_camera_state(&mut self, camera: usize, state: CameraState) {
        self.camera_states[camera] = state;
        lock(&self.shared.left_out)[camera] = !matches!(state, CameraState::InUse { .. });
    }

    /// `DEVICE_INFO`.
    fn on_device_info(&mut self, txid: u32) {
        let info = DeviceInfo {
            device_id: self.device_id,
            uptime_s: u32::try_from(self.started.elapsed().as_secs()).unwrap_or(u32::MAX),
            reset_reason: RESET_POWER_ON,
            last_fault: 0,
            fault_count: 0,
            uart_version: UART_VERSION,
            ag32_boot_id: self.ag32_boot_id,
            bitstream_sha256_prefix: BITSTREAM_PREFIX,
            c5_identity: self.update.firmware().to_owned(),
            ag32_identity: AG32_IDENTITY.to_owned(),
            name: self.params.name().to_owned(),
            image_flags: self.update.image_flags(),
            boot_number: SIM_BOOT_NUMBER,
            log_flags: if self.recording_armed {
                LOG_RECORDING_ARMED
            } else {
                0
            },
        };

        match info.encode() {
            Ok(result) => self.ack(txid, ControlType::DeviceInfo, result),
            Err(_) => self.refuse(
                txid,
                ControlType::DeviceInfo,
                ReasonCode::Failed,
                "info does not fit",
            ),
        }
    }

    // -----------------------------------------------------------------
    // Configure

    /// `CONFIGURE_CAPTURE` and `CONFIGURE_DEVICE`.
    fn on_configure(&mut self, txid: u32, domain: Domain, request: &Configure) {
        let control_type = match domain {
            Domain::Capture => ControlType::ConfigureCapture,
            Domain::Device => ControlType::ConfigureDevice,
        };

        if domain == Domain::Capture && self.update.self_test_running() {
            self.refuse(
                txid,
                control_type,
                ReasonCode::UpdateActive,
                "update self-test running",
            );
            return;
        }

        let stopped = self.capture().0 == CaptureState::Stopped;
        let applied = match self.params.apply(domain, request, stopped) {
            Ok(applied) => applied,
            Err(failure) => {
                self.refuse_at(
                    txid,
                    control_type,
                    failure.reason,
                    failure.detail,
                    failure.text,
                );
                return;
            }
        };

        // A reply that does not fit one datagram is a refusal, not silence.
        let Ok(result) = applied.reply.encode() else {
            self.refuse(txid, control_type, ReasonCode::Failed, "reply does not fit");
            return;
        };
        self.ack(txid, control_type, result);

        // Changes are reported after the answer, at debug level.
        for note in &applied.notes {
            self.shared.log(note);
            self.send_log(LogSource::C5, LogLevel::Debug, note);
        }
        if let Some((previous, new)) = applied.policy_lowered {
            let text = format!("data encryption policy lowered from {previous} to {new}");

            self.shared.log(&text);
            self.send_log(LogSource::C5, LogLevel::Warning, &text);
            self.send_event(Event::EncryptionPolicy { previous, new });
        }
    }

    // -----------------------------------------------------------------
    // Capture state changes

    /// Starts a state change that takes simulated AG32 time.
    fn begin_change(&mut self, txid: u32, request: ControlType, now: Instant) {
        let (current, _) = self.capture();
        let due = now + self.command_delay;

        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        conn.pending = Some(Pending { txid, request, due });

        // Forwarding stops while the "AG32" works. An AG32 reboot only
        // disturbs capture that is not stopped already.
        let state = match request {
            ControlType::StopCapture => CaptureState::Stopping,
            ControlType::DeviceAction if current == CaptureState::Stopped => CaptureState::Stopped,
            ControlType::DeviceAction => CaptureState::Stopping,
            _ => CaptureState::Starting,
        };
        self.shared.stat(|s| s.capture_state = state);
        self.shared.set_run(None, None, [0.0; 3]);
    }

    /// Completes a pending state change once its delay has elapsed.
    pub(super) fn finish_pending(&mut self, now: Instant) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        if !conn.pending.as_ref().is_some_and(|p| p.due <= now) {
            return;
        }
        let Some(pending) = conn.pending.take() else {
            return;
        };
        let (conn_id, data_addr, data_key) = (conn.id, conn.data_addr, conn.data_key.clone());

        match pending.request {
            ControlType::StopCapture => {
                self.shared
                    .stat(|s| s.capture_state = CaptureState::Stopped);
                self.shared.log("capture stopped");

                self.ack(pending.txid, ControlType::StopCapture, Vec::new());
                self.send_log(LogSource::C5, LogLevel::Info, "capture stopped");
            }
            ControlType::DeviceAction => self.finish_ag32_reboot(),
            request => {
                let (mut epoch, mut sent) = (0, 0);
                self.shared.stat(|s| {
                    s.epoch = next_epoch(s.epoch);
                    s.capture_state = CaptureState::Running;
                    epoch = s.epoch;
                    sent = s.records_sent.iter().sum::<u64>();
                });
                self.run_baseline = sent;
                // The rates are read here: the parameters that decide them
                // change only while capture is stopped.
                let rates = self.params.frame_rates();
                self.shared
                    .set_run(Some((epoch, data_addr)), data_key, rates);
                self.shared.log(&format!("capture started, epoch {epoch}"));

                self.reply_session(
                    pending.txid,
                    &S2C::EpochStarted {
                        conn_id,
                        request_type: request,
                        epoch,
                    },
                );
                self.send_log(
                    LogSource::C5,
                    LogLevel::Info,
                    &format!("capture started epoch {epoch}"),
                );
            }
        }
    }

    /// The simulated AG32 is back: a new boot id, then the news. The `ACK`
    /// went out with the request.
    fn finish_ag32_reboot(&mut self) {
        let boot_id = self.reboot_ag32_state();

        self.send_log(LogSource::Ag32, LogLevel::Info, "sim AG32 booted");
        self.send_event(Event::Ag32Rebooted {
            boot_id,
            reset_cause: 1,
        });
    }

    /// A new simulated AG32 boot: a new boot id, capture stopped, and no
    /// memory of the cameras it left out. Returns the boot id.
    fn reboot_ag32_state(&mut self) -> u32 {
        let boot_id = loop {
            let id = random_u32();
            if id != self.ag32_boot_id {
                break id;
            }
        };
        self.ag32_boot_id = boot_id;

        for camera in 0..self.camera_states.len() {
            self.set_camera_state(camera, CameraState::InUse { silent: None });
        }

        self.shared
            .stat(|s| s.capture_state = CaptureState::Stopped);
        self.shared.log("AG32 rebooted");

        boot_id
    }

    /// `LOG_READ`: every area is empty in the simulator. This boot is
    /// generation [`SIM_BOOT_NUMBER`], the others hold nothing (generation 0).
    fn on_log_read(&mut self, txid: u32, read: LogRead) {
        let held = if read.area == LogArea::CurrentBoot {
            SIM_BOOT_NUMBER
        } else {
            0
        };

        if read.generation != 0 && read.generation != held {
            self.refuse(
                txid,
                ControlType::LogRead,
                ReasonCode::InvalidParam,
                "no such generation",
            );
            return;
        }

        let chunk = LogChunk {
            area: read.area,
            end: true,
            generation: held,
            offset: read.offset,
            total: 0,
            data: Vec::new(),
        };
        match chunk.encode() {
            Ok(result) => self.ack(txid, ControlType::LogRead, result),
            Err(_) => self.refuse(
                txid,
                ControlType::LogRead,
                ReasonCode::Failed,
                "encode failed",
            ),
        }
    }

    // -----------------------------------------------------------------
    // DEVICE_ACTION

    /// `DEVICE_ACTION`.
    fn on_device_action(&mut self, txid: u32, action: DeviceAction, now: Instant) {
        const TYPE: ControlType = ControlType::DeviceAction;

        match action {
            DeviceAction::Reboot => {
                self.ack(txid, TYPE, Vec::new());
                self.restart_c5("reboot", now, None);
            }
            DeviceAction::RebootAg32 => {
                if self.update.self_test_running() {
                    self.refuse(
                        txid,
                        TYPE,
                        ReasonCode::UpdateActive,
                        "update self-test running",
                    );
                } else if self.conn.as_ref().is_some_and(|c| c.data_key.is_some()) {
                    // The new AG32 boot would repeat its epochs under the data
                    // key: answer at once, end the connection, then reboot.
                    self.ack(txid, TYPE, Vec::new());
                    self.end_connection(
                        "AG32 rebooted",
                        now,
                        Some((EndingReason::Rekey, String::new())),
                    );
                    self.reboot_ag32_state();
                } else {
                    // Answered at once, as the C5 does; the AG32 boot takes
                    // the simulated time and is announced with AG32_REBOOTED.
                    self.ack(txid, TYPE, Vec::new());
                    self.begin_change(txid, TYPE, now);
                }
            }
            DeviceAction::EnterSetup => {
                self.ack(txid, TYPE, Vec::new());
                self.restart_c5("enter setup", now, Some(self.setup_silence));
            }
            DeviceAction::FactoryReset { confirm } => {
                if confirm != CONFIRM_VALUE {
                    self.refuse(txid, TYPE, ReasonCode::Denied, "wrong confirmation");
                    return;
                }
                self.ack(txid, TYPE, Vec::new());

                // Settings and sessions are erased; the device key stays.
                self.params.factory_reset();
                self.session_seen.clear();
                if self.store.clear().is_err() {
                    self.shared.stat(|s| s.store_write_errors += 1);
                }

                self.restart_c5("factory reset", now, Some(self.setup_silence));
            }
            DeviceAction::ListSessions { first } => self.on_list_sessions(txid, first, now),
            DeviceAction::RevokeSession(session_id) => self.on_revoke_session(txid, session_id),

            // The simulator keeps no stored logs: nothing is pushed, so
            // nothing can be confirmed, and recording only sets the flag.
            DeviceAction::LogDelivered { .. } => {
                self.refuse(
                    txid,
                    TYPE,
                    ReasonCode::InvalidParam,
                    "not a current pushed area",
                );
            }
            DeviceAction::RecordNextBoot { arm } => {
                self.recording_armed = arm;
                self.ack(txid, TYPE, Vec::new());
            }
            DeviceAction::ClearLogs { confirm } => {
                if confirm != CONFIRM_VALUE {
                    self.refuse(txid, TYPE, ReasonCode::Denied, "wrong confirmation");
                } else {
                    self.ack(txid, TYPE, Vec::new());
                }
            }
            DeviceAction::TestFault(_) => {
                self.refuse(
                    txid,
                    TYPE,
                    ReasonCode::Unsupported,
                    "the simulator does not crash",
                );
            }
            DeviceAction::Other { .. } => {
                self.refuse(txid, TYPE, ReasonCode::Unsupported, "unknown action");
            }
        }
    }

    /// The C5 restarts: the caller has sent the `ACK`, then the connection ends
    /// with `CONNECTION_ENDING` `RESTART`, volatile settings are lost, a ready
    /// update boots, and with `silence` the device stays mute for that long
    /// (setup mode).
    fn restart_c5(&mut self, reason: &'static str, now: Instant, silence: Option<Duration>) {
        // A second restarting action while one is pending changes nothing.
        if self.restart.is_some() {
            return;
        }

        self.send_event(Event::ConnectionEnding {
            reason: EndingReason::Restart as u8,
            pc_name: String::new(),
        });
        self.restart = Some(PendingRestart {
            at: now + RESTART_DELAY,
            reason,
            silence,
        });
    }

    /// The restart announced by [`Self::restart_c5`]: the connection ends
    /// (already announced), and the device boots.
    pub(super) fn restart_now(&mut self, reason: &str, now: Instant, silence: Option<Duration>) {
        self.end_connection(reason, now, None);

        // Nonces and settings live in RAM; the saved settings come back.
        self.issued.clear();
        self.params.reboot();
        self.update.on_restart(now);

        if let Some(silence) = silence {
            self.silent_until = Some(now + silence);
            self.next_discovery = now + silence;
        }
    }

    /// `LIST_SESSIONS`: the page that starts at `first`.
    fn on_list_sessions(&mut self, txid: u32, first: u8, now: Instant) {
        let current = self.conn.as_ref().map(|conn| conn.session_id);

        let entries: Vec<_> = self
            .store
            .sessions()
            .iter()
            .map(|stored| {
                // Sessions loaded from disk count from the simulator's start.
                let seen = self
                    .session_seen
                    .iter()
                    .find(|(seen_id, _)| *seen_id == stored.id)
                    .map_or(self.started, |(_, at)| *at);
                let idle = now.saturating_duration_since(seen).as_secs();

                SessionEntry {
                    session_id: stored.id,
                    idle_s: u32::try_from(idle).unwrap_or(u32::MAX),
                    current: Some(stored.id) == current,
                    pc_name: stored.pc_name.clone(),
                }
            })
            .collect();

        match SessionPage::of(&entries, first).and_then(|page| page.encode()) {
            Ok(result) => self.ack(txid, ControlType::DeviceAction, result),
            Err(_) => self.refuse(
                txid,
                ControlType::DeviceAction,
                ReasonCode::Failed,
                "list does not fit",
            ),
        }
    }

    /// `REVOKE_SESSION`: one session, or all but the current one for id zero.
    fn on_revoke_session(&mut self, txid: u32, session_id: SessionId) {
        const TYPE: ControlType = ControlType::DeviceAction;
        let Some(current) = self.conn.as_ref().map(|conn| conn.session_id) else {
            return;
        };

        let saved = if session_id == SessionId::default() {
            self.store.remove_others(&current).map(|_| ())
        } else if session_id == current {
            self.refuse(
                txid,
                TYPE,
                ReasonCode::InvalidParam,
                "cannot revoke the current session",
            );
            return;
        } else {
            // An unknown id is not an error: there is nothing to do.
            self.store.remove(&session_id).map(|_| ())
        };

        if let Err(error) = saved {
            self.shared.stat(|s| s.store_write_errors += 1);
            self.shared
                .log(&format!("session store write failed: {error}"));
        }
        self.session_seen.retain(|(id, _)| self.store.contains(id));

        self.ack(txid, TYPE, Vec::new());
    }

    // -----------------------------------------------------------------
    // UPDATE_BEGIN

    /// `UPDATE_BEGIN`: checks, opens the upload socket and answers the ticket.
    fn on_update_begin(&mut self, txid: u32, request: &UpdateBegin) {
        const TYPE: ControlType = ControlType::UpdateBegin;
        let conn_id = self.conn_id();

        if self.update.self_test_running() {
            self.refuse(
                txid,
                TYPE,
                ReasonCode::InvalidState,
                "update self-test running",
            );
            return;
        }

        // Zero bytes cancel whatever is pending.
        if request.image_bytes == 0 {
            self.update.cancel(conn_id);
            self.ack(txid, TYPE, Vec::new());
            return;
        }

        if self.capture().0 != CaptureState::Stopped {
            self.refuse(
                txid,
                TYPE,
                ReasonCode::InvalidState,
                "capture must be stopped",
            );
        } else if self.update.transfer_active() {
            self.refuse(
                txid,
                TYPE,
                ReasonCode::UpdateActive,
                "an update is in progress",
            );
        } else if request.image_bytes > MAX_IMAGE_BYTES {
            self.refuse(txid, TYPE, ReasonCode::InvalidParam, "image too large");
        } else {
            self.open_update_socket(txid, request, conn_id);
        }
    }

    /// Opens the TCP socket on the control socket's IP and answers the ticket.
    fn open_update_socket(&mut self, txid: u32, request: &UpdateBegin, conn_id: u32) {
        const TYPE: ControlType = ControlType::UpdateBegin;

        let ticket = self
            .socket
            .local_addr()
            .and_then(|addr| self.update.begin(addr.ip(), request, conn_id));

        match ticket {
            Ok(ticket) => {
                self.shared.log(&format!(
                    "update of {} bytes announced ({}), upload port {}",
                    request.image_bytes, request.version, ticket.port
                ));
                self.ack(txid, TYPE, ticket.encode());
            }
            Err(error) => {
                self.shared
                    .log(&format!("cannot open the update socket: {error}"));
                self.refuse(txid, TYPE, ReasonCode::Failed, "cannot open update socket");
            }
        }
    }
}
