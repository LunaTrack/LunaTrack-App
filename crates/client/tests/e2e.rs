//! End-to-end behaviour that spans several subsystems: forged and replayed
//! control packets, mixed data faults, a simulator restart and repeated
//! sustained loss.

mod common;

use std::time::{Duration, Instant};

use client::{Client, ClientError, SessionState};
use codec::reconstruct;
use common::*;
use protocol::{CaptureState, ControlType, S2C};
use sim::{FaultConfig, SimHandle, synthetic_frame};

const LIMIT: Duration = Duration::from_secs(8);

fn is_epoch_started(m: &S2C) -> bool {
    matches!(m, S2C::EpochStarted { .. })
}

fn is_running_pong(m: &S2C) -> bool {
    matches!(
        m,
        S2C::Pong {
            capture_state: CaptureState::Running,
            ..
        }
    )
}

fn is_pong(m: &S2C) -> bool {
    matches!(m, S2C::Pong { .. })
}

fn is_stop_ack(m: &S2C) -> bool {
    matches!(
        m,
        S2C::Ack {
            request_type: ControlType::StopCapture,
            ..
        }
    )
}

fn is_accept(m: &S2C) -> bool {
    matches!(m, S2C::Handshake(r) if r.accepted)
}

/// A simulator, a relay in front of its control path, and a paired client.
async fn relayed_pair(
    dir: &TempDir,
    tweak: impl FnOnce(&mut client::ClientConfig),
) -> (SimHandle, Relay, Client) {
    let port = reserve_port();
    let relay = Relay::start(port);
    let back = relay.back_addr();
    let sim = start_sim(port, None, |c| c.discovery_target = back);
    relay.set_sim(sim.control_addr());

    let client = start_client(dir.path(), port, relay.front_addr(), tweak).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    assert_eq!(
        client.devices()[0].addr.as_deref(),
        Some(relay.front_addr().to_string().as_str()),
        "the client talks to the relay"
    );
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    (sim, relay, client)
}

/// A simulator and a client that is paired and connected to it.
async fn connected_pair(
    dir: &TempDir,
    tweak: impl FnOnce(&mut sim::SimConfig),
) -> (SimHandle, Client) {
    let port = reserve_port();
    let sim = start_sim(port, None, tweak);
    let client = start_client(dir.path(), port, sim.control_addr(), |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");

    (sim, client)
}

/// Asserts a delivered frame equals the reference reconstruction.
fn assert_exact(frame: &client::FrameUpdate) {
    let expected = reconstruct(&synthetic_frame(frame.stream, frame.frame_index));
    assert!(
        frame.pixels == expected,
        "stream {} frame {} (epoch {}) differs from the reference",
        frame.stream,
        frame.frame_index,
        frame.epoch
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replayed_genuine_replies_change_nothing() {
    // Property: a correctly authenticated reply captured earlier and sent again
    // is not accepted: not when idle, and not while a request is waiting for
    // its own (different) txid. Client state, epoch and the device stay put.
    let dir = TempDir::new("replay");
    // Slow pings: the lost replies below must not take the session offline first.
    let (sim, relay, client) = relayed_pair(&dir, |c| {
        c.ping_interval_ms = 400;
        c.offline_after_missed_pings = 6;
    })
    .await;
    client.start_capture().await.expect("start capture");
    wait_for(LIMIT, "a PONG that reports Running", || {
        !relay.recorded_where(is_running_pong).is_empty()
    })
    .await;
    client.stop_capture().await.expect("stop capture");

    // Genuine packets of three kinds, all valid for this connection.
    let stale: Vec<Vec<u8>> = [is_epoch_started, is_running_pong, is_stop_ack]
        .into_iter()
        .map(|select| relay.recorded_where(select).remove(0))
        .collect();
    let view = client.session();
    let device_epoch = sim.stats().epoch;
    assert!(matches!(
        view.state,
        SessionState::Connected { epoch: None, .. }
    ));

    // Idle replay, long enough for the two-in-a-row PONG reconciliation to act.
    for _ in 0..8 {
        for datagram in &stale {
            relay.inject(datagram);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    assert_eq!(client.session(), view);
    assert_eq!(client.stats().control.restarts, 0);
    assert_eq!(sim.stats().epoch, device_epoch, "no RESTART was provoked");

    // With every reply to a START lost, only a replay could complete it.
    sim.set_faults(FaultConfig {
        drop_control_reply_rate: 1.0,
        ..FaultConfig::default()
    });
    let injector = async {
        for _ in 0..30 {
            for datagram in &stale {
                relay.inject(datagram);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let (started, ()) = tokio::join!(client.start_capture(), injector);
    sim.set_faults(FaultConfig::default());

    assert_eq!(started, Err(ClientError::Timeout));
    assert_eq!(
        epoch_of(&client),
        None,
        "a replayed EPOCH_STARTED is not adopted"
    );
    assert!(is_connected(&client));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_replayed_handshake_accept_does_not_hijack_a_new_handshake() {
    // Property: an old authentic HANDSHAKE accept, replayed while the client
    // handshakes again, fails the check under the new connection key; the real
    // answer is used, and the new connection works.
    let dir = TempDir::new("replayaccept");
    let (_sim, relay, client) = relayed_pair(&dir, |_| {}).await;
    let old = relay.recorded_where(is_accept).remove(0);
    let old_conn_id = match protocol::decode_s2c(&old).expect("decode").message {
        S2C::Handshake(r) => r.conn_id,
        other => panic!("not a handshake: {other:?}"),
    };

    client.disconnect().await.expect("disconnect");
    let injector = async {
        for _ in 0..100 {
            relay.inject(&old);
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    };
    let (connected, ()) = tokio::join!(client.connect(sim_id(), false), injector);

    connected.expect("connect with the stored session");
    assert!(is_connected(&client));
    let accepts = relay.recorded_where(is_accept);
    assert_eq!(accepts.len(), 2);
    let new_conn_id = match protocol::decode_s2c(&accepts[1]).expect("decode").message {
        S2C::Handshake(r) => r.conn_id,
        other => panic!("not a handshake: {other:?}"),
    };
    assert_ne!(new_conn_id, old_conn_id);
    assert!(
        client.status().await.is_ok(),
        "the new connection key works"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replies_with_a_wrong_tag_are_ignored_and_the_genuine_one_wins() {
    // Property: a reply of the right connection and txid whose tag (or body,
    // under the old tag) was altered resolves nothing. The request is
    // retransmitted and completes with the genuine reply; the connection
    // stays up even when a few PONGs are damaged.
    let dir = TempDir::new("tamper");
    let (sim, relay, client) = relayed_pair(&dir, |_| {}).await;

    for how in [Tamper::Tag, Tamper::Body] {
        let sent = relay.to_sim();
        let before = relay.tampered();
        relay.tamper_next(how, is_epoch_started, 1);

        let started = Instant::now();
        let epoch = client.restart_capture().await.expect("restart capture");

        // The first reply was damaged; only a retransmission (50 ms) can finish.
        assert_eq!(relay.tampered(), before + 1, "{how:?}");
        assert!(started.elapsed() >= Duration::from_millis(45), "{how:?}");
        assert!(relay.to_sim() >= sent + 2, "{how:?}: retransmitted");
        assert_eq!(epoch_of(&client), Some(epoch));
        assert_eq!(epoch, sim.stats().epoch, "{how:?}: not the altered epoch");
    }

    // Two damaged PONGs are two misses, below the offline threshold of three.
    relay.tamper_next(Tamper::Tag, is_pong, 2);
    let until = Instant::now() + Duration::from_millis(900);
    while Instant::now() < until {
        assert!(
            is_connected(&client),
            "a damaged PONG must not end the session"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(relay.tampered(), 4);
    assert_eq!(client.stats().control.restarts, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mixed_isolated_faults_cost_no_restart_and_no_wrong_frame() {
    // Property: low rates of loss, duplication and reordering together never
    // cause a restart, all three streams keep delivering, and every delivered
    // frame equals the reference.
    let dir = TempDir::new("mixed");
    let (sim, client) = connected_pair(&dir, |_| {}).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    let epoch = client.start_capture().await.expect("start capture");
    sim.set_faults(FaultConfig {
        drop_rate: 0.003,
        duplicate_rate: 0.005,
        reorder_rate: 0.005,
        ..FaultConfig::default()
    });

    let until = Instant::now() + Duration::from_secs(6);
    while Instant::now() < until {
        log.pump();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    log.pump();

    let stats = client.stats();
    let sent = sim.stats();
    println!(
        "mixed faults: dropped {} duplicated {} reordered {}; control {:?}; streams {:?}",
        sent.records_dropped,
        sent.records_duplicated,
        sent.records_reordered,
        stats.control,
        stats
            .streams
            .iter()
            .map(|s| (s.frames_decoded, s.frames_discarded, s.chunks_lost))
            .collect::<Vec<_>>()
    );
    assert!(sent.records_dropped > 0 && sent.records_duplicated > 0 && sent.records_reordered > 0);
    assert_eq!(stats.control.restarts, 0, "{:?}", stats.control);
    assert_eq!(epoch_of(&client), Some(epoch));
    for stream in 0..3 {
        // 6 s at 20 fps is 120 frames per stream; isolated losses cost a few.
        assert!(
            log.count(stream) >= 90,
            "stream {stream}: {}",
            log.count(stream)
        );
    }

    // Pixels are exact; only the index label may lag after a discard, and by
    // no more than the discards of that stream.
    for frame in &log.frames {
        let discards = stats.streams[usize::from(frame.stream)].frames_discarded;
        assert_eq!(frame.epoch, epoch);
        assert!(
            frame_drift(frame, discards as i64).is_some(),
            "stream {} frame {} is not a reference frame",
            frame.stream,
            frame.frame_index
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restarted_simulator_is_reconnected_but_capture_needs_a_start() {
    // Property: when the device restarts mid-capture the client goes Offline
    // and reconnects with its stored session (the key is long gone). The new
    // device is stopped and the client does not start it by itself
    // (`Connected` with no epoch, no frames); a user's start gives a new
    // epoch whose frames are exact.
    let dir = TempDir::new("simrestart");
    let store = dir.path().join("sim-sessions.json");
    let port = reserve_port();
    let first = start_sim(port, Some(store.clone()), |_| {});
    let addr = first.control_addr();
    let client = start_client(dir.path(), port, addr, |_| {}).await;
    wait_for(LIMIT, "the simulator to be listed", || sees_sim(&client)).await;
    client
        .pair(sim_id(), KEY.to_owned(), false)
        .await
        .expect("pair");
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    client.start_capture().await.expect("start capture");
    log.until(LIMIT, "frames before the restart", |l| {
        (0..3).all(|s| l.count(s) >= 3)
    })
    .await;

    first.shutdown();
    wait_for(LIMIT, "the Offline state", || is_offline(&client)).await;

    // Same key, id, store and control port: the same device after a reboot.
    let second = start_sim(port, Some(store), |c| c.control_bind = addr);
    wait_for(
        Duration::from_secs(12),
        "the automatic reconnection",
        || is_connected(&client),
    )
    .await;

    assert_eq!(second.stats().handshakes_accepted, 1);
    assert_eq!(second.stats().handshakes_rejected, 0);
    assert!(client.devices()[0].paired);
    assert_eq!(
        client.session().state,
        SessionState::Connected {
            capture: client::CaptureView::Stopped,
            epoch: None
        }
    );

    // The client leaves the stopped device alone.
    log.pump();
    log.frames.clear();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    log.pump();
    assert!(log.frames.is_empty(), "a stopped device sends nothing");
    assert_eq!(epoch_of(&client), None);
    assert_eq!(second.stats().epoch, 0, "no START was sent by the client");

    let epoch = client.start_capture().await.expect("start capture again");
    log.until(LIMIT, "frames of the new run", |l| {
        (0..3).all(|s| l.count_in_epoch(s, epoch) >= 5)
    })
    .await;
    for frame in &log.frames {
        assert_eq!(frame.epoch, epoch);
        assert_exact(frame);
    }
    assert_eq!(client.stats().control.restarts, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeated_sustained_loss_restarts_at_a_bounded_rate_and_then_settles() {
    // Property: loss that never ends makes the client restart capture again and
    // again, but never in a tight loop (each run must first fill the policy's
    // evidence thresholds). Once the loss is gone a new epoch delivers exact
    // frames and the restart count stops growing.
    let dir = TempDir::new("repeated");
    let (sim, client) = connected_pair(&dir, |_| {}).await;
    let mut log = FrameLog::new(client.take_frame_receiver().expect("frame receiver"));
    client.start_capture().await.expect("start capture");
    log.until(LIMIT, "frames before the loss", |l| {
        (0..3).all(|s| l.count(s) >= 2)
    })
    .await;

    sim.set_faults(FaultConfig {
        drop_rate: 0.6,
        ..FaultConfig::default()
    });
    let observe = Duration::from_secs(6);
    let started = Instant::now();
    while started.elapsed() < observe {
        // Frames are not looked at here; drain them so the channel stays empty.
        log.pump();
        log.frames.clear();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let restarts = client.stats().control.restarts;
    println!("{restarts} restarts in 6 s under 60 % loss");

    // Several in a row, yet bounded: a run must first collect 10 frames or 100
    // chunks of evidence, so four restarts a second is already generous (a tight
    // loop would be limited only by the 250 ms retry pause and the round trip).
    assert!(restarts >= 3, "{restarts} restarts under sustained loss");
    assert!(restarts <= 24, "{restarts} restarts in 6 s");

    // The epoch running now may have begun under the loss, and its monitor keeps
    // that evidence for a whole window. Weighed against the first clean frames
    // and chunks it can still rightly earn one more restart (4 of 10 frames, or
    // 11 of 100 chunks, which clean traffic takes about 0.7 s to reach). So the
    // count can only be expected to settle once no window holds a discarded
    // frame; a lost chunk always ends in a discard, so that covers chunks too.
    sim.set_faults(FaultConfig::default());
    log.frames.clear();
    log.until(
        Duration::from_secs(20),
        "clean frames and a loss window without discards in the newest epoch",
        |l| {
            let epoch = l.frames.last().map(|f| f.epoch);
            epoch.is_some_and(|e| (0..3).all(|s| l.count_in_epoch(s, e) >= 6))
                && client
                    .stats()
                    .streams
                    .iter()
                    .all(|s| s.window_discarded == 0)
        },
    )
    .await;
    assert!(is_connected(&client));
    let settled = client.stats().control.restarts;

    // Longer than the loss window: if the monitor were still unhappy it would fire.
    log.frames.clear();
    tokio::time::sleep(Duration::from_millis(3000)).await;
    log.pump();
    assert_eq!(client.stats().control.restarts, settled, "restarts stopped");
    assert!(!log.frames.is_empty());
    // The epoch may have begun just before the loss ended, so a label can lag.
    for frame in &log.frames {
        assert!(
            frame_drift(frame, 3).is_some(),
            "corrupt frame {}",
            frame.frame_index
        );
    }
}
