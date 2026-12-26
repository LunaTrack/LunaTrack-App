//! Background tasks of the session.
//!
//! - `devices_loop` keeps the device list and the idle state current.
//! - `auto_connect_loop` connects paired devices that show up (and reconnects
//!   an offline one), probing while it waits.
//! - `unsolicited_loop` applies the device's `LOG` lines and `EVENT`s.
//! - `notice_loop` answers the receiver's restart requests with `RESTART_CAPTURE`.
//! - `stats_loop` emits `Stats` events.
//! - `ping_loop` (one per connection) pings the device and declares it offline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use codec::RestartReason;
use protocol::{DeviceId, RequestKind};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::MissedTickBehavior;

use crate::control::{Connection, RequestResult, Unsolicited};
use crate::events::{CaptureView, ClientEvent, LogLevel, SessionState};
use crate::receiver::{Notice, ReceiverSnapshot};
use crate::registry::format_device_id;
use crate::session::{Attempt, Inner, PongCheck, RateSample, RateState};
use crate::util::lock;

/// First pause between failed `RESTART_CAPTURE` attempts; doubles up to the cap.
const RESTART_BACKOFF_START: Duration = Duration::from_millis(250);

/// Longest pause between failed `RESTART_CAPTURE` attempts.
const RESTART_BACKOFF_MAX: Duration = Duration::from_secs(5);

/// Starts the long-lived tasks.
pub(crate) fn spawn_all(
    inner: &Arc<Inner>,
    notices: UnboundedReceiver<Notice>,
    unsolicited: UnboundedReceiver<Unsolicited>,
) {
    let handles = vec![
        tokio::spawn(devices_loop(Arc::clone(inner))),
        tokio::spawn(auto_connect_loop(Arc::clone(inner))),
        tokio::spawn(notice_loop(Arc::clone(inner), notices)),
        tokio::spawn(unsolicited_loop(Arc::clone(inner), unsolicited)),
        tokio::spawn(stats_loop(Arc::clone(inner))),
    ];

    lock(&inner.tasks).extend(handles);
}

/// Publishes the device list whenever discovery changes it.
async fn devices_loop(inner: Arc<Inner>) {
    let mut shutdown = inner.shutdown_listener.clone();
    let mut changes = inner.discovery.subscribe_changes();

    // A device heard before this task subscribed would otherwise go unnoticed.
    inner.refresh_idle_state();
    inner.publish_devices();

    loop {
        tokio::select! {
            () = shutdown.wait() => return,
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
            }
        }

        inner.refresh_idle_state();
        inner.publish_devices();
    }
}

/// Connects to paired devices as they appear.
///
/// Every `DISCOVERY` and every reconnect interval it looks for a paired device
/// that is free (not serving another PC), has auto-connect on, and is not
/// suppressed or refused. While idle or offline it also probes, because a
/// device serving nobody still answers a `PROBE`.
async fn auto_connect_loop(inner: Arc<Inner>) {
    let mut shutdown = inner.shutdown_listener.clone();
    let mut heard = inner.discovery.subscribe_heard();
    let interval = Duration::from_millis(inner.config.timing.reconnect_interval_ms.max(1));

    let mut tick = tokio::time::interval(interval);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut searching_ticks = 0;

    loop {
        let periodic = tokio::select! {
            () = shutdown.wait() => return,
            _ = heard.changed() => false,
            _ = tick.tick() => true,
        };

        if periodic {
            probe_known_devices(&inner, interval, &mut searching_ticks).await;
        }

        inner.forget_free_holders();
        auto_connect_once(&inner, interval).await;
    }
}

/// Probes for the devices an idle or offline client would connect to.
///
/// A C5 answers each source at most once per 100 ms, so a tick never sends it
/// two probes: either unicast probes or one broadcast, never both, since the
/// broadcast reaches the same devices.
///
/// - A device announcing itself (broadcasting, so serving nobody) needs no probe.
/// - A busy device heard within two intervals is probed at its address; its
///   answer keeps it listed.
/// - A device not heard for longer is searched for: ticks alternate between a
///   unicast probe at its last address and a broadcast probe, which finds it
///   at a new address. Without any known address every tick broadcasts.
///
/// `searching_ticks` counts the consecutive ticks with a device being searched
/// for and picks the alternation.
///
/// After a takeover the taken device is probed too, auto-connect or not: the
/// new holder keeps it from broadcasting, and only a probe answer keeps it
/// listed, so the user can connect back.
async fn probe_known_devices(inner: &Inner, interval: Duration, searching_ticks: &mut u32) {
    let taken = {
        let session = lock(&inner.session);
        let resting = matches!(
            session.state,
            SessionState::Idle
                | SessionState::Discovered
                | SessionState::Offline
                | SessionState::TakenOver { .. }
        );
        if !resting {
            *searching_ticks = 0;
            return;
        }

        session
            .active
            .as_ref()
            .filter(|_| matches!(session.state, SessionState::TakenOver { .. }))
            .map(|a| a.device_id)
    };

    let known: Vec<_> = {
        let registry = lock(&inner.registry);

        registry
            .devices()
            .iter()
            .filter(|d| d.auto_connect || Some(d.device_id) == taken)
            .map(|d| (d.device_id, d.last_addr))
            .collect()
    };

    // Sort the devices into unicast targets and devices being searched for.
    let mut unicast = Vec::new();
    let mut searching = false;
    let mut blind = false;
    for (id, last_addr) in known {
        let heard = inner.discovery.get(&id);

        // Its own DISCOVERY keeps arriving; nothing to ask.
        if let Some(device) = &heard
            && device.announced
            && device.last_seen.elapsed() < interval
        {
            continue;
        }

        let fresh = heard
            .as_ref()
            .is_some_and(|d| d.last_seen.elapsed() <= interval * 2);
        let addr = heard.map(|d| d.addr).or(last_addr);

        searching |= !fresh;
        match addr {
            Some(addr) => unicast.push((addr, id)),
            None => blind = true,
        }
    }

    // Unicast on odd searching ticks (and whenever nothing is searched for),
    // broadcast on even ones.
    *searching_ticks = if searching { *searching_ticks + 1 } else { 0 };
    let broadcast = blind || (searching && *searching_ticks % 2 == 0);

    // A failed probe is retried at a later tick.
    if broadcast {
        let _ = inner.discovery.probe().await;
    } else {
        for (addr, id) in unicast {
            let _ = inner.discovery.probe_at(addr, id).await;
        }
    }
}

/// One pass of the automatic connection logic.
async fn auto_connect_once(inner: &Arc<Inner>, gap: Duration) {
    let auto_ids: Vec<DeviceId> = lock(&inner.registry)
        .devices()
        .iter()
        .filter(|d| d.auto_connect)
        .map(|d| d.device_id)
        .collect();
    if auto_ids.is_empty() {
        return;
    }

    // A free, paired, welcome device that was not tried a moment ago.
    let now = Instant::now();
    let candidate = {
        let session = lock(&inner.session);

        if session.auto_connect_held {
            return;
        }

        // Not after a takeover either: the client serves one device, and a
        // connection to another would replace the notice the user has not
        // acted on yet.
        if !matches!(
            session.state,
            SessionState::Idle | SessionState::Discovered | SessionState::Offline
        ) {
            return;
        }

        inner.discovery.snapshot().into_iter().find(|d| {
            !d.active
                && auto_ids.contains(&d.device_id)
                && !session.needs_pairing.contains(&d.device_id)
                && !session.suppressed.contains(&d.device_id)
                && session
                    .last_attempt
                    .get(&d.device_id)
                    .is_none_or(|t| now.duration_since(*t) >= gap)
        })
    };
    let Some(candidate) = candidate else {
        note_takeover(inner);

        return;
    };

    // An operation in flight (a user's pair or connect) wins.
    let Ok(op) = inner.op_lock.try_lock() else {
        return;
    };

    let quiet = {
        let mut session = lock(&inner.session);
        if !matches!(
            session.state,
            SessionState::Idle | SessionState::Discovered | SessionState::Offline
        ) {
            return;
        }

        session.last_attempt.insert(candidate.device_id, now);

        // An offline device is retried without flicker in the state.
        matches!(session.state, SessionState::Offline)
            && session
                .active
                .as_ref()
                .is_some_and(|a| a.device_id == candidate.device_id)
    };

    inner.log(
        LogLevel::Info,
        format!("connecting to {}", format_device_id(&candidate.device_id)),
    );
    if let Err(error) = inner
        .establish(&op, candidate.device_id, Attempt::default(), quiet, false)
        .await
    {
        tracing::debug!("automatic connection failed: {error}");
    }
}

/// Applies the verified `LOG` and `EVENT` messages of the control socket.
async fn unsolicited_loop(inner: Arc<Inner>, mut messages: UnboundedReceiver<Unsolicited>) {
    let mut shutdown = inner.shutdown_listener.clone();

    loop {
        let message = tokio::select! {
            () = shutdown.wait() => return,
            message = messages.recv() => message,
        };
        let Some(message) = message else { return };

        inner.on_unsolicited(message);
    }
}

/// Handles restart requests from the receiver one at a time.
async fn notice_loop(inner: Arc<Inner>, mut notices: UnboundedReceiver<Notice>) {
    let mut shutdown = inner.shutdown_listener.clone();

    loop {
        let notice = tokio::select! {
            () = shutdown.wait() => return,
            notice = notices.recv() => notice,
        };
        let Some(Notice::RestartRequested { epoch, reason }) = notice else {
            return;
        };

        tokio::select! {
            () = shutdown.wait() => return,
            () = recover(&inner, epoch, reason) => {}
        }
    }
}

/// Sustained loss: `RESTART_CAPTURE` until the device starts a new epoch.
///
/// The receiver has already stopped itself. State is `Recovering` until
/// `EPOCH_STARTED`; failed attempts are retried with a growing pause. The loop
/// ends when the connection goes away or the user stops or restarts capture.
async fn recover(inner: &Arc<Inner>, epoch: u16, reason: RestartReason) {
    let text = format!("{reason:?}");

    // Only a request about the epoch we are decoding is current.
    let (generation, restarts) = {
        let mut session = lock(&inner.session);
        let current = matches!(
            session.state,
            SessionState::Connected { epoch: Some(e), .. } if e == epoch
        );
        if !current {
            return;
        }

        session.restarts += 1;
        session.last_restart_reason = Some(text.clone());
        session.state = SessionState::Recovering {
            reason: text.clone(),
        };

        (session.generation, session.restarts)
    };
    tracing::warn!(epoch, restarts, reason = %text, "automatic restart requested");
    inner.emit(LogLevel::Warn, format!("restarting capture: {text}"));
    inner.publish_session();

    // A stalled camera may be one the device left out without telling us (a
    // lost event); the restart then runs without it.
    inner.refresh_cameras().await;

    let mut backoff = RESTART_BACKOFF_START;
    loop {
        let guard = inner.control.lock_state().await;

        // The user may have stopped capture, or the link may be gone, meanwhile.
        let conn = {
            let session = lock(&inner.session);
            let recovering = matches!(session.state, SessionState::Recovering { .. });
            if !recovering || session.generation != generation {
                return;
            }

            session.active.as_ref().and_then(|a| a.conn.clone())
        };
        let Some(conn) = conn else { return };

        let result = inner
            .control
            .request_locked(&guard, &conn, RequestKind::Restart)
            .await;

        // Apply a success while holding the lock, so nothing interleaves.
        match result {
            RequestResult::EpochStarted(new_epoch) => {
                if inner.set_connected(generation, CaptureView::Running, Some(new_epoch)) {
                    inner.receiver.start_epoch(new_epoch);
                    tracing::info!(epoch = new_epoch, restarts, "capture restarted after loss");
                    inner.emit(
                        LogLevel::Info,
                        format!("capture restarted, epoch {new_epoch}"),
                    );
                }
                return;
            }
            RequestResult::Disconnected => return,
            other => {
                inner.log(LogLevel::Warn, format!("restart request failed: {other:?}"));
            }
        }
        drop(guard);

        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(RESTART_BACKOFF_MAX);
    }
}

/// Computes rates and emits `Stats` events.
async fn stats_loop(inner: Arc<Inner>) {
    let mut shutdown = inner.shutdown_listener.clone();
    let interval = Duration::from_millis(inner.config.timing.stats_interval_ms.max(10));

    let mut tick = tokio::time::interval(interval);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_sent = None;
    let mut summary = Summary::new(
        Duration::from_millis(inner.config.timing.summary_interval_ms.max(10)),
        inner.receiver.snapshot(),
    );

    loop {
        tokio::select! {
            () = shutdown.wait() => return,
            _ = tick.tick() => {}
        }

        update_rates(&inner);
        summary.tick(&inner);

        // Quiet clients stay quiet: only changed values are emitted.
        let stats = inner.stats_view();
        if last_sent.as_ref() != Some(&stats) {
            last_sent = Some(stats.clone());
            let _ = inner.events.send(ClientEvent::Stats(stats));
        }
    }
}

/// The periodic INFO summary of a capture, per stream.
///
/// Figures cover the time since the previous summary, so they show the
/// recent rate rather than the average of the whole capture.
struct Summary {
    interval: Duration,
    at: Instant,
    previous: ReceiverSnapshot,
}

impl Summary {
    fn new(interval: Duration, snapshot: ReceiverSnapshot) -> Self {
        Self {
            interval,
            at: Instant::now(),
            previous: snapshot,
        }
    }

    /// Logs the summary when it is due and a capture is running.
    fn tick(&mut self, inner: &Inner) {
        if self.at.elapsed() < self.interval {
            return;
        }

        let snapshot = inner.receiver.snapshot();
        let seconds = self.at.elapsed().as_secs_f64().max(0.001);

        // Counters restart with a connection, so a smaller value only means a
        // new baseline.
        let epoch = match lock(&inner.session).state {
            SessionState::Connected {
                epoch: Some(epoch), ..
            } => Some(epoch),
            _ => None,
        };
        if let Some(epoch) = epoch {
            for stream in 0..snapshot.streams.len() {
                let (new, old) = (&snapshot.streams[stream], &self.previous.streams[stream]);
                let decoded = new.frames_decoded.saturating_sub(old.frames_decoded);

                tracing::info!(
                    stream,
                    epoch,
                    fps = (decoded as f64 / seconds * 10.0).round() / 10.0,
                    chunks_lost = new.sequencer.lost.saturating_sub(old.sequencer.lost),
                    frames_discarded = new.frames_discarded.saturating_sub(old.frames_discarded),
                    window_s = seconds.round() as u64,
                    "capture summary"
                );
            }
        }

        self.at = Instant::now();
        self.previous = snapshot;
    }
}

/// Logs once when the offline device reports an active PC connection.
///
/// Either another PC took the device over, or the device still holds our
/// dead connection until its idle timeout. Automatic connection waits for the
/// device to be free again; only an explicit `connect` takes it over.
fn note_takeover(inner: &Inner) {
    let device = {
        let mut session = lock(&inner.session);
        let Some(active) = session.active.as_ref().filter(|_| !session.takeover_noted) else {
            return;
        };
        if !matches!(session.state, SessionState::Offline) {
            return;
        }

        let id = active.device_id;
        let taken = inner.discovery.get(&id).is_some_and(|d| d.active);
        if !taken {
            return;
        }

        session.takeover_noted = true;

        // Whoever uses the device now decides about its capture.
        session.resume.cancel();

        id
    };

    tracing::info!(
        device = %device.short(),
        "device reports an active PC connection (another PC took it over, or its idle timeout is still running); waiting"
    );
}

/// How long the rates count before they are published. The stats tick is
/// 100 ms, far shorter than the gaps between frame bursts, so the rates count
/// over a whole second and then start again.
const RATE_PERIOD: Duration = Duration::from_secs(1);

/// Counts records and decoded frames over [`RATE_PERIOD`] and publishes the
/// per-second rates at its end.
fn update_rates(inner: &Inner) {
    let snapshot = inner.receiver.snapshot();
    let mut sample = RateSample {
        at: Instant::now(),
        records: [0; 3],
        decoded: [0; 3],
    };

    for (stream, stats) in snapshot.streams.iter().enumerate().take(3) {
        sample.records[stream] =
            stats.sequencer.released + stats.sequencer.duplicates + stats.sequencer.stale;
        sample.decoded[stream] = stats.frames_decoded;
    }

    lock(&inner.rates).push(sample);
}

impl RateState {
    /// Takes the counters of one stats tick. Once a period has passed since
    /// the period's first sample, the rates become the counts over it per
    /// second and a new period starts; in between they keep the last value.
    pub(crate) fn push(&mut self, sample: RateSample) {
        let Some(start) = self.period_start else {
            self.period_start = Some(sample);
            return;
        };

        // Counters that went back belong to a new receiver run (a reconnect):
        // the period starts over from them.
        let went_back = (0..3)
            .any(|s| sample.records[s] < start.records[s] || sample.decoded[s] < start.decoded[s]);
        if went_back {
            self.period_start = Some(sample);
            return;
        }

        let elapsed = sample.at.saturating_duration_since(start.at);
        if elapsed < RATE_PERIOD {
            return;
        }

        // Divided by the real elapsed time: a late tick does not inflate the rate.
        let seconds = elapsed.as_secs_f32();
        for stream in 0..3 {
            self.records_per_s[stream] =
                (sample.records[stream] - start.records[stream]) as f32 / seconds;
            self.decode_fps[stream] =
                (sample.decoded[stream] - start.decoded[stream]) as f32 / seconds;
        }

        self.period_start = Some(sample);
    }
}

/// Pings the device every interval; too many missed `PONG`s mean offline.
///
/// A `PING` is never retransmitted: each round sends a new one and waits up to
/// one interval for its answer.
pub(crate) async fn ping_loop(inner: Arc<Inner>, conn: Arc<Connection>, generation: u64) {
    let mut shutdown = inner.shutdown_listener.clone();
    let interval = Duration::from_millis(inner.config.ping_interval_ms.max(1));
    let limit = inner.config.offline_after_missed_pings.max(1);
    let mut missed = 0u32;
    let mut mismatches = 0u32;

    loop {
        let sent = Instant::now();

        let result = tokio::select! {
            () = shutdown.wait() => return,
            result = inner.control.ping(&conn, interval) => result,
        };

        match result {
            RequestResult::Pong { capture_state, .. } => {
                missed = 0;

                // A mismatch must persist for two PONGs before it is acted on,
                // so a reply racing a capture change cannot trigger it.
                let check = inner.on_pong(generation, capture_state, sent.elapsed());
                mismatches = if check == PongCheck::Consistent {
                    0
                } else {
                    mismatches + 1
                };
                if mismatches >= 2 {
                    mismatches = 0;
                    tracing::info!(
                        ?check,
                        generation,
                        "PONG disagrees with the followed epoch; reconciling"
                    );
                    match check {
                        PongCheck::NoEpoch => inner.reconcile_restart(generation).await,
                        PongCheck::DeviceStopped => inner.reconcile_stopped(generation).await,
                        PongCheck::Consistent => {}
                    }
                }

                // The device sends an event once. While a camera is out, ask,
                // so that a lost event cannot leave it marked for ever.
                if inner.any_camera_out(generation) {
                    inner.refresh_cameras().await;
                }
            }

            RequestResult::Timeout => {
                missed += 1;
                tracing::warn!(missed, limit, generation, "PING unanswered");
                if missed >= limit {
                    inner.go_offline(generation, "device stopped answering; offline");
                    return;
                }
            }

            // The connection was closed or replaced: this loop is obsolete.
            _ => return,
        }

        let next = tokio::time::Instant::from_std(sent + interval);
        tokio::select! {
            () = shutdown.wait() => return,
            () = tokio::time::sleep_until(next) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds one sample per 100 ms tick into `state` with `total` frames so far.
    fn feed(state: &mut RateState, start: Instant, tick: u64, total: u64) {
        state.push(RateSample {
            at: start + Duration::from_millis(100 * tick),
            records: [total, 0, 0],
            decoded: [total, 0, 0],
        });
    }

    #[test]
    fn bursty_frames_give_the_count_of_each_second() {
        // Property: bursts of 5 frames every 200 ms read as 25 fps, though
        // single 100 ms ticks alternate between 0 and 5 frames.
        let mut state = RateState::default();
        let start = Instant::now();
        let mut total = 0;

        for tick in 0..=20 {
            if tick % 2 == 1 {
                total += 5;
            }
            feed(&mut state, start, tick, total);
        }

        assert_eq!(state.decode_fps[0], 25.0);
    }

    #[test]
    fn the_rate_appears_after_one_period_and_holds_in_between() {
        // Property: nothing is published before a full second, and the value
        // stays until the next second ends.
        let mut state = RateState::default();
        let start = Instant::now();

        for tick in 0..10 {
            feed(&mut state, start, tick, tick * 3);
        }
        assert_eq!(state.decode_fps[0], 0.0);

        feed(&mut state, start, 10, 30);
        assert_eq!(state.decode_fps[0], 30.0);

        feed(&mut state, start, 11, 30);
        assert_eq!(state.decode_fps[0], 30.0);
    }

    #[test]
    fn a_stopped_stream_reads_zero_after_one_period() {
        // Property: once frames stop, the next full second reads zero.
        let mut state = RateState::default();
        let start = Instant::now();

        for tick in 0..=10 {
            feed(&mut state, start, tick, tick * 3);
        }
        assert_eq!(state.decode_fps[0], 30.0);

        for tick in 11..=20 {
            feed(&mut state, start, tick, 30);
        }
        assert_eq!(state.decode_fps[0], 0.0);
    }

    #[test]
    fn a_counter_reset_starts_a_new_period() {
        // Property: after a reconnect the counters restart from zero and the
        // next second counts from there, not from the old totals.
        let mut state = RateState::default();
        let start = Instant::now();

        feed(&mut state, start, 0, 1000);
        feed(&mut state, start, 1, 0);
        feed(&mut state, start, 11, 25);

        assert_eq!(state.decode_fps[0], 25.0);
    }
}
