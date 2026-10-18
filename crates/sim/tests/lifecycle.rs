//! Connection takeover and liveness.

mod common;

use std::time::{Duration, Instant};

use common::*;
use protocol::{Auth, C2S, CaptureState, DeviceId, RequestKind, S2C, encode_c2s};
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
    // Property: a valid handshake from another PC ends the first connection:
    // capture stops, the first PC is ignored, the second PC is served and data
    // goes to the second PC only.
    let (rig, mut first) = connected(|_| {});
    assert!(matches!(
        first.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    assert!(recv_datagram(&first.data, WAIT).is_some());

    // The second PC learns a fresh nonce by probing (the sim is not broadcasting).
    let mut second = Pc::new(rig.addr);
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
