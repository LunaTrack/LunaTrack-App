//! Connection takeover, liveness and connection end.

mod common;

use std::time::{Duration, Instant};

use common::*;
use protocol::{
    Auth, C2S, CaptureState, ControlType, DeviceAction, DeviceId, ReasonCode, RequestKind, S2C,
    SessionId, UpdateBegin, UpdateState, UpdateStatus, encode_c2s,
};
use sha2::{Digest, Sha256};
use sim::{DEFAULT_TEST_KEY, FaultConfig};

/// Total records sent over all streams.
fn total_sent(rig: &Rig) -> u64 {
    rig.sim.stats().records_sent.iter().sum()
}

/// Waits until `check` holds or `limit` passes.
fn wait_until(limit: Duration, check: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + limit;

    while Instant::now() < deadline {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    check()
}

#[test]
fn second_client_takes_over_the_connection() {
    // Property: a handshake with TAKEOVER from another PC ends the first
    // connection, and the first PC is told TAKEN_OVER with the second PC's name.
    // Capture stops, the first PC is ignored, the second PC is served and data
    // goes to the second PC only.
    let (rig, mut first) = connected(|_| {});
    assert!(matches!(
        first.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    assert!(recv_datagram(&first.data, WAIT).is_some());

    // The second PC learns a fresh nonce by probing (the sim is not broadcasting).
    let mut second = Pc::new(rig.addr);
    second.name = "second-pc".to_owned();
    second.takeover = true;
    let probe = encode_c2s(
        &C2S::Probe {
            device_filter: DeviceId::default(),
        },
        1,
        1,
        Auth::None,
    )
    .expect("encode probe");
    second.sock.send_to(&probe, rig.addr).expect("send");
    let discovery = recv_discovery(&second.sock, WAIT).expect("unicast DISCOVERY");
    assert!(discovery.active);

    let taken = second.pair(DEFAULT_TEST_KEY, &discovery);
    assert!(taken.response.accepted);

    // The notice comes before the connection is cut off.
    assert_eq!(next_ending(&first, WAIT), Some((1, "second-pc".to_owned())));

    let stats = rig.sim.stats();
    assert_eq!(stats.connections_ended, 1);
    assert_eq!(stats.handshakes_accepted, 2);
    assert_eq!(stats.capture_state, CaptureState::Stopped);
    assert!(stats.connected);

    // The first PC no longer gets answers, and its data stream is gone.
    first.send_request(RequestKind::Ping);
    first.expect_silence();
    std::thread::sleep(Duration::from_millis(100));
    drain(&first.data);
    assert!(recv_datagram(&first.data, QUIET).is_none());

    match second.call(RequestKind::Ping) {
        S2C::Pong { capture_state, .. } => assert_eq!(capture_state, CaptureState::Stopped),
        other => panic!("expected PONG, got {other:?}"),
    }

    assert!(matches!(
        second.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    assert!(recv_datagram(&second.data, WAIT).is_some());
}

#[test]
fn second_client_without_takeover_gets_in_use() {
    // Property: a handshake without TAKEOVER is refused with IN_USE, and the
    // reason text is the holder's name. The holder stays connected, and the
    // refused request's nonce is consumed, so it cannot be replayed with
    // TAKEOVER.
    let (rig, mut first) = connected(|_| {});

    let mut second = Pc::new(rig.addr);
    second.name = "second-pc".to_owned();
    let discovery = second.probe();
    assert!(discovery.active);

    let refused = second.pair(DEFAULT_TEST_KEY, &discovery);
    assert!(!refused.response.accepted);
    assert_eq!(refused.response.reason, ReasonCode::InUse);
    assert_eq!(refused.response.reason_text, "test-pc");
    assert!(second.conn.is_none());

    assert!(matches!(first.call(RequestKind::Ping), S2C::Pong { .. }));

    // The same c5_nonce with a fresh pc_nonce and TAKEOVER: consumed, so stale.
    second.takeover = true;
    let replay = second.handshake(
        Mode::Key(DEFAULT_TEST_KEY),
        discovery.device_id,
        discovery.nonce,
        SessionId::default(),
    );
    assert_eq!(replay.response.reason, ReasonCode::StaleNonce);

    let stats = rig.sim.stats();
    assert_eq!(stats.connections_ended, 0);
    assert!(stats.connected);
}

#[test]
fn disconnect_frees_the_device_at_once() {
    // Property: DISCONNECT is answered with ACK and then the connection ends
    // without a notice. The device is free at once, long before the idle
    // timeout, and a request on the old connection gets no reply.
    let (rig, mut pc) = connected(|c| c.idle_timeout_ms = 10_000);

    let reply = pc.call(RequestKind::Disconnect);
    assert!(ack_result(reply, ControlType::Disconnect).is_empty());
    pc.expect_silence();

    let discovery = rig.fresh_discovery();
    assert!(!discovery.active);

    let stats = rig.sim.stats();
    assert!(!stats.connected);
    assert_eq!(stats.connections_ended, 1);
    assert_eq!(stats.capture_state, CaptureState::Stopped);

    pc.send_request(RequestKind::Ping);
    pc.expect_silence();
}

#[test]
fn disconnect_is_answered_during_a_pending_change() {
    // Property: DISCONNECT is answered while a START is still pending, and
    // the pending START never answers into the connection that ended.
    let (rig, mut pc) = connected(|c| c.command_delay_ms = 1000);

    pc.send_request(RequestKind::Start);
    let disconnect = pc.send_request(RequestKind::Disconnect);
    assert!(matches!(
        pc.await_reply(disconnect, WAIT),
        Some(S2C::Ack {
            request_type: ControlType::Disconnect,
            ..
        })
    ));

    // Past the simulated AG32 time, the dropped START stays silent.
    std::thread::sleep(Duration::from_millis(1200));
    pc.expect_silence();
    let stats = rig.sim.stats();
    assert!(!stats.connected);
    assert_eq!(stats.capture_state, CaptureState::Stopped);
    assert_eq!(stats.connections_ended, 1);
}

#[test]
fn same_session_from_another_endpoint_replaces_with_notice() {
    // Property: a session-mode handshake with the active session from another
    // socket is accepted without TAKEOVER, and the old PC is told REPLACED.
    let (rig, first) = connected(|_| {});
    let (session_id, session_key) = first.session.clone().expect("paired");

    let mut second = Pc::new(rig.addr);
    let discovery = second.probe();
    assert!(discovery.active);

    let resumed = second.handshake(
        Mode::Session(&session_key),
        discovery.device_id,
        discovery.nonce,
        session_id,
    );
    assert!(resumed.response.accepted);
    assert_eq!(resumed.response.session_id, session_id);

    assert_eq!(next_ending(&first, WAIT), Some((5, String::new())));
    assert_eq!(rig.sim.stats().connections_ended, 1);
}

#[test]
fn idle_timeout_announces_idle() {
    // Property: after silence the idle timeout ends the connection, and the PC
    // is told IDLE (reason 4) before the end.
    let (rig, pc) = connected(|c| c.idle_timeout_ms = 600);

    assert_eq!(
        next_ending(&pc, Duration::from_secs(5)),
        Some((4, String::new()))
    );
    assert!(!rig.fresh_discovery().active);
    assert_eq!(rig.sim.stats().connections_ended, 1);
}

#[test]
fn reboot_announces_restart() {
    // Property: REBOOT is ACKed, then the PC is told RESTART (reason 2); the
    // connection stands until the restart and is gone after it.
    let (rig, mut pc) = connected(|_| {});

    let reply = pc.call(RequestKind::DeviceAction(DeviceAction::Reboot));
    ack_result(reply, ControlType::DeviceAction);
    assert_eq!(next_ending(&pc, WAIT), Some((2, String::new())));
    assert!(rig.sim.stats().connected, "held until the restart");
    std::thread::sleep(RESTART_WAIT);
    assert!(!rig.sim.stats().connected);
}

#[test]
fn takeover_refused_during_update() {
    // Property: while an update waits for its upload, a takeover is refused
    // with UPDATE_ACTIVE, even with TAKEOVER set, and the holder stays connected.
    let (rig, mut first) = connected(|_| {});

    let data = vec![7u8; 1000];
    let body = UpdateBegin {
        image_bytes: data.len() as u32,
        sha256: Sha256::digest(&data).into(),
        version: "9.9.9+gtest.cafe0002".to_owned(),
    };
    ack_result(
        first.call(RequestKind::UpdateBegin(body)),
        ControlType::UpdateBegin,
    );
    let status = UpdateStatus::decode(&ack_result(
        first.call(RequestKind::UpdateStatus),
        ControlType::UpdateStatus,
    ))
    .expect("an update status");
    assert_eq!(status.state, UpdateState::WaitingForTcp);

    let mut second = Pc::new(rig.addr);
    second.takeover = true;
    let discovery = second.probe();
    let refused = second.pair(DEFAULT_TEST_KEY, &discovery);
    assert!(!refused.response.accepted);
    assert_eq!(refused.response.reason, ReasonCode::UpdateActive);

    assert!(matches!(first.call(RequestKind::Ping), S2C::Pong { .. }));
    assert_eq!(rig.sim.stats().connections_ended, 0);
}

#[test]
fn silent_mode_ignores_control_and_the_connection_times_out() {
    // Property: with `silent` every control packet is ignored, so the PC sees
    // PING go unanswered and the server ends the connection by idle timeout.
    let (rig, mut pc) = connected(|c| c.idle_timeout_ms = 500);
    assert!(matches!(pc.call(RequestKind::Ping), S2C::Pong { .. }));

    rig.sim.set_faults(FaultConfig {
        silent: true,
        ..FaultConfig::default()
    });
    pc.send_request(RequestKind::Ping);
    pc.expect_silence();
    assert!(rig.sim.stats().control_dropped >= 1);

    assert!(wait_until(Duration::from_secs(5), || !rig
        .sim
        .stats()
        .connected));
    let discovery = rig.fresh_discovery();
    assert!(!discovery.active);
}

#[test]
fn idle_connection_ends_and_broadcasting_resumes() {
    // Property: without verified packets the connection ends after the idle
    // timeout, data stops, capture reads STOPPED and DISCOVERY (inactive)
    // resumes; regular pings keep a connection alive.
    let (rig, mut pc) = connected(|c| c.idle_timeout_ms = 600);
    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));

    // Pings every 100 ms for 1.2 s keep the connection up (twice the timeout).
    for _ in 0..12 {
        assert!(matches!(pc.call(RequestKind::Ping), S2C::Pong { .. }));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(rig.sim.stats().connected);

    // Silence: wait for an inactive DISCOVERY.
    drain(&rig.disc);
    let discovery = recv_discovery(&rig.disc, Duration::from_secs(5)).expect("DISCOVERY resumes");
    assert!(!discovery.active);
    assert_eq!(next_ending(&pc, WAIT), Some((4, String::new())));

    let stats = rig.sim.stats();
    assert!(!stats.connected);
    assert_eq!(stats.capture_state, CaptureState::Stopped);
    assert_eq!(stats.connections_ended, 1);

    // The data stream has stopped.
    std::thread::sleep(Duration::from_millis(200));
    let before = total_sent(&rig);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(total_sent(&rig), before);

    // The old connection key is dead; a new pairing works.
    pc.send_request(RequestKind::Ping);
    pc.expect_silence();
    let mut again = Pc::new(rig.addr);
    let fresh = rig.fresh_discovery();
    assert!(again.pair(DEFAULT_TEST_KEY, &fresh).response.accepted);
}
