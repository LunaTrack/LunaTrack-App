//! Discovery, handshake and session-request behaviour of the simulator.

mod common;

use std::time::Duration;

use common::*;
use protocol::{
    Auth, C2S, CaptureState, ControlType, DeviceId, FLAG_NACK, FLAG_RESPONSE, Nonce, ReasonCode,
    RequestKind, S2C, SessionId, TRAILER_BYTES, decode_s2c, derive_session_key, encode_c2s,
};
use sim::{DEFAULT_DEVICE_ID, DEFAULT_TEST_KEY, FaultConfig, SimConfig};

#[test]
fn discovery_uses_fresh_nonces_and_probe_gets_unicast_reply() {
    // Property: every broadcast carries a new nonce, and a matching PROBE is
    // answered by a unicast DISCOVERY (rate-limited per source).
    let rig = Rig::start(|_| {});

    let first = recv_discovery(&rig.disc, WAIT).expect("first broadcast");
    let second = recv_discovery(&rig.disc, WAIT).expect("second broadcast");
    let third = recv_discovery(&rig.disc, WAIT).expect("third broadcast");

    assert_eq!(first.device_id, DEFAULT_DEVICE_ID);
    assert_eq!(first.name, "facial-sim");
    assert!(!first.active);
    assert_eq!(first.src, rig.addr);
    assert_ne!(first.nonce, second.nonce);
    assert_ne!(second.nonce, third.nonce);

    let pc = Pc::new(rig.addr);
    let probe = encode_c2s(
        &C2S::Probe {
            device_filter: DeviceId::default(),
        },
        1,
        1,
        Auth::None,
    )
    .expect("encode probe");

    // Two probes in a row: only the first one is answered.
    pc.sock.send_to(&probe, rig.addr).expect("send");
    pc.sock.send_to(&probe, rig.addr).expect("send");
    let reply = recv_discovery(&pc.sock, WAIT).expect("unicast DISCOVERY");
    assert_eq!(reply.device_id, DEFAULT_DEVICE_ID);
    assert!(recv_discovery(&pc.sock, QUIET).is_none());

    // A filter for another device is ignored.
    let other = encode_c2s(
        &C2S::Probe {
            device_filter: DeviceId([9; 8]),
        },
        1,
        1,
        Auth::None,
    )
    .expect("encode probe");
    std::thread::sleep(Duration::from_millis(150));
    pc.sock.send_to(&other, rig.addr).expect("send");
    assert!(recv_discovery(&pc.sock, QUIET).is_none());
}

#[test]
fn key_handshake_persists_session_for_a_later_session_handshake() {
    // Property: a key-mode handshake stores a session id that a new simulator
    // instance with the same store file accepts in session mode.
    let store = TempFile::new("persist");
    let path = store.path().to_path_buf();

    let first = Rig::start(|c| c.session_store = Some(path.clone()));
    let mut pc = Pc::new(first.addr);
    let discovery = first.fresh_discovery();
    let paired = pc.pair(DEFAULT_TEST_KEY, &discovery);

    assert!(paired.response.accepted);
    assert_eq!(paired.response.reason, ReasonCode::Ok);
    assert_ne!(paired.response.session_id, SessionId::default());
    assert_ne!(paired.response.conn_id, 0);
    assert!(store.path().exists());

    let session_id = paired.response.session_id;
    let session_key =
        derive_session_key(DEFAULT_TEST_KEY.as_bytes(), &DEFAULT_DEVICE_ID, &session_id);
    drop(first);

    let second = Rig::start(|c| c.session_store = Some(path.clone()));
    let mut pc = Pc::new(second.addr);
    let discovery = second.fresh_discovery();
    let resumed = pc.handshake(
        Mode::Session(&session_key),
        discovery.device_id,
        discovery.nonce,
        session_id,
    );

    assert!(resumed.response.accepted);
    assert_eq!(resumed.response.session_id, session_id);
    assert_eq!(second.sim.stats().handshakes_accepted, 1);
}

#[test]
fn handshake_rejections_use_the_spec_reason_codes() {
    // Property: each failed check yields its reason code with a zero trailer,
    // and the checks run in the spec order.
    let rig = Rig::start(|_| {});
    let mut pc = Pc::new(rig.addr);
    let none = SessionId::default();

    // Wrong key: BAD_PROOF, flags RESPONSE|NACK, zero trailer.
    let d = rig.fresh_discovery();
    let bad = pc.handshake(
        Mode::Key("A-DIFFERENT-KEY-OF-SUFFICIENT-LENGTH"),
        d.device_id,
        d.nonce,
        none,
    );
    assert!(!bad.response.accepted);
    assert_eq!(bad.response.reason, ReasonCode::BadProof);
    assert_eq!(bad.header.flags, FLAG_RESPONSE | FLAG_NACK);
    assert!(
        bad.bytes[bad.bytes.len() - TRAILER_BYTES..]
            .iter()
            .all(|&b| b == 0)
    );
    assert_eq!(bad.response.conn_id, 0);

    // A rejection does not consume the nonce, so the right key still works.
    let ok = pc.pair(DEFAULT_TEST_KEY, &d);
    assert!(ok.response.accepted);

    // Reusing the consumed nonce: STALE_NONCE.
    let reused = pc.pair(DEFAULT_TEST_KEY, &d);
    assert_eq!(reused.response.reason, ReasonCode::StaleNonce);

    // A nonce the server never issued: STALE_NONCE as well.
    let invented = pc.handshake(
        Mode::Key(DEFAULT_TEST_KEY),
        d.device_id,
        Nonce([7; 16]),
        none,
    );
    assert_eq!(invented.response.reason, ReasonCode::StaleNonce);

    // Unknown session id in session mode: UNKNOWN_SESSION.
    let probe = encode_c2s(
        &C2S::Probe {
            device_filter: DeviceId::default(),
        },
        1,
        1,
        Auth::None,
    )
    .expect("encode probe");
    pc.sock.send_to(&probe, rig.addr).expect("send");
    let d = recv_discovery(&pc.sock, WAIT).expect("unicast DISCOVERY");
    let ghost = SessionId([0xAB; 8]);
    let key = derive_session_key(DEFAULT_TEST_KEY.as_bytes(), &d.device_id, &ghost);
    let unknown = pc.handshake(Mode::Session(&key), d.device_id, d.nonce, ghost);
    assert_eq!(unknown.response.reason, ReasonCode::UnknownSession);

    // Wrong device id wins over a stale nonce: WRONG_DEVICE.
    let wrong = pc.handshake(
        Mode::Key(DEFAULT_TEST_KEY),
        DeviceId([1; 8]),
        Nonce([8; 16]),
        none,
    );
    assert_eq!(wrong.response.reason, ReasonCode::WrongDevice);

    let stats = rig.sim.stats();
    assert_eq!(stats.handshakes_accepted, 1);
    assert_eq!(stats.handshakes_rejected, 5);
}

#[test]
fn handshake_retransmission_gets_the_cached_response() {
    // Property: when the first handshake response is lost, a retransmission
    // with the same pc_nonce receives the same accepted connection, and no
    // second connection or session is created.
    let rig = Rig::start(|_| {});
    let mut pc = Pc::new(rig.addr);
    let d = rig.fresh_discovery();

    rig.sim.set_faults(FaultConfig {
        drop_control_reply_rate: 1.0,
        ..FaultConfig::default()
    });
    assert!(
        pc.try_handshake(
            Mode::Key(DEFAULT_TEST_KEY),
            d.device_id,
            d.nonce,
            SessionId::default()
        )
        .is_none()
    );
    rig.sim.set_faults(FaultConfig::default());

    let retried = pc.retransmit_handshake(2).expect("cached response");
    assert!(retried.response.accepted);
    assert!(matches!(pc.call(RequestKind::Ping), S2C::Pong { .. }));

    let stats = rig.sim.stats();
    assert_eq!(stats.handshakes_accepted, 1);
    assert_eq!(stats.replies_dropped, 1);
}

#[test]
fn invalid_session_packets_get_no_reply() {
    // Property: forged trailers, wrong conn_id, a foreign source endpoint and
    // out-of-window txids are ignored; an exact duplicate gets the cached reply.
    let (rig, mut pc) = connected(|_| {});

    let txid = pc.send_request(RequestKind::Ping);
    let (_, _, pong) = pc.recv_reply(WAIT).expect("PONG");
    pc.expect_silence();

    // Forged trailer.
    let mut forged = pc.build_request(10, 1, RequestKind::Ping);
    let last = forged.len() - 1;
    forged[last] ^= 0x01;
    pc.sock.send_to(&forged, rig.addr).expect("send");
    pc.expect_silence();

    // Wrong conn_id, correctly signed with the right key.
    let conn = pc.conn.as_ref().expect("connected");
    let wrong_conn = encode_c2s(
        &C2S::Session(protocol::SessionRequest {
            conn_id: conn.id.wrapping_add(1),
            kind: RequestKind::Ping,
        }),
        1,
        11,
        Auth::Conn(&conn.key),
    )
    .expect("encode");
    pc.sock.send_to(&wrong_conn, rig.addr).expect("send");
    pc.expect_silence();

    // A valid packet from another source endpoint.
    let intruder = big_socket();
    let valid = pc.build_request(12, 1, RequestKind::Ping);
    intruder.send_to(&valid, rig.addr).expect("send");
    assert!(recv_datagram(&intruder, QUIET).is_none());

    // txid 0 is never valid.
    let zero = pc.build_request(0, 1, RequestKind::Ping);
    pc.sock.send_to(&zero, rig.addr).expect("send");
    pc.expect_silence();

    // Exact duplicate of the first PING (attempt 2): the cached reply, byte for byte.
    let again = pc.build_request(txid, 2, RequestKind::Ping);
    pc.sock.send_to(&again, rig.addr).expect("send");
    let (_, _, cached) = pc.recv_reply(WAIT).expect("cached PONG");
    assert_eq!(cached, pong);

    // The real packet still works afterwards (nothing was consumed by the forgeries).
    let ok = pc.build_request(12, 1, RequestKind::Ping);
    pc.sock.send_to(&ok, rig.addr).expect("send");
    assert!(matches!(pc.await_reply(12, WAIT), Some(S2C::Pong { .. })));

    assert!(rig.sim.stats().control_dropped >= 4);
}

#[test]
fn ping_status_configure_and_busy() {
    // Property: PING -> PONG, STATUS -> ACK, CONFIGURE -> NACK UNSUPPORTED,
    // and a different state change during a pending one -> NACK BUSY.
    let (rig, mut pc) = connected(|c: &mut SimConfig| c.command_delay_ms = 250);
    let conn_id = pc.conn.as_ref().expect("connected").id;

    match pc.call(RequestKind::Ping) {
        S2C::Pong {
            conn_id: id,
            capture_state,
            epoch,
        } => {
            assert_eq!(id, conn_id);
            assert_eq!(capture_state, CaptureState::Stopped);
            assert_eq!(epoch, 0);
        }
        other => panic!("expected PONG, got {other:?}"),
    }

    // Sim-specific STATUS result: state, epoch (u16 LE), cameras, fps.
    match pc.call(RequestKind::Status) {
        S2C::Ack {
            request_type,
            result,
            ..
        } => {
            assert_eq!(request_type, ControlType::Status);
            assert_eq!(result, vec![0, 0, 0, 3, 20]);
        }
        other => panic!("expected ACK, got {other:?}"),
    }

    match pc.call(RequestKind::Configure(Vec::new())) {
        S2C::Nack {
            reason,
            request_type,
            ..
        } => {
            assert_eq!(reason, ReasonCode::Unsupported);
            assert_eq!(request_type, ControlType::ConfigureCapture);
        }
        other => panic!("expected NACK, got {other:?}"),
    }

    // START is pending for 250 ms; STOP in the meantime is refused, PING is answered,
    // and a retransmitted START is not answered until the change is done.
    let start = pc.send_request(RequestKind::Start);
    let stop = pc.send_request(RequestKind::Stop);
    match pc.await_reply(stop, WAIT) {
        Some(S2C::Nack { reason, .. }) => assert_eq!(reason, ReasonCode::Busy),
        other => panic!("expected BUSY, got {other:?}"),
    }

    let ping = pc.send_request(RequestKind::Ping);
    match pc.await_reply(ping, WAIT) {
        Some(S2C::Pong { capture_state, .. }) => {
            assert_eq!(capture_state, CaptureState::Starting);
        }
        other => panic!("expected PONG, got {other:?}"),
    }

    let retransmit = pc.build_request(start, 2, RequestKind::Start);
    pc.sock.send_to(&retransmit, rig.addr).expect("send");
    match pc.await_reply(start, WAIT) {
        Some(S2C::EpochStarted { epoch, .. }) => assert_eq!(epoch, 1),
        other => panic!("expected EPOCH_STARTED, got {other:?}"),
    }

    // After completion the retransmission is answered from the cache.
    pc.sock.send_to(&retransmit, rig.addr).expect("send");
    assert!(matches!(
        pc.await_reply(start, WAIT),
        Some(S2C::EpochStarted { epoch: 1, .. })
    ));
}

#[test]
fn handshake_responses_echo_txid_and_have_valid_shape() {
    // Property: the response header echoes txid 1 and is decodable.
    let rig = Rig::start(|_| {});
    let mut pc = Pc::new(rig.addr);
    let d = rig.fresh_discovery();

    let reply = pc.pair(DEFAULT_TEST_KEY, &d);
    let decoded = decode_s2c(&reply.bytes).expect("decode");

    assert_eq!(decoded.header.txid, 1);
    assert_eq!(decoded.header.flags, FLAG_RESPONSE);
}

#[test]
fn store_write_failure_still_issues_a_usable_session() {
    // Property: when the session store cannot be written, a key handshake is
    // still accepted with the real (nonzero) session id, the id works for a
    // session handshake in the same instance, and the failure is counted.
    let missing = TempFile::new("nodir");
    let path = missing.path().join("no-such-dir").join("store.json");
    let rig = Rig::start(|c| c.session_store = Some(path.clone()));
    let mut pc = Pc::new(rig.addr);

    let paired = pc.pair(DEFAULT_TEST_KEY, &rig.fresh_discovery());
    assert!(paired.response.accepted);
    assert_ne!(paired.response.session_id, SessionId::default());
    assert_eq!(rig.sim.stats().store_write_errors, 1);

    let session_id = paired.response.session_id;
    let session_key =
        derive_session_key(DEFAULT_TEST_KEY.as_bytes(), &DEFAULT_DEVICE_ID, &session_id);
    let d = pc.probe();
    let resumed = pc.handshake(
        Mode::Session(&session_key),
        d.device_id,
        d.nonce,
        session_id,
    );

    assert!(resumed.response.accepted);
    assert_eq!(resumed.response.session_id, session_id);
}
