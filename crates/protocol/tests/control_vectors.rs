use protocol::{
    Auth, C5ToPc, CaptureState, ConnKey, ControlError, ControlType, DeviceId, HandshakeMode,
    HandshakeRequest, HandshakeResponse, Nonce, PcToC5, ReasonCode, RequestKind, SessionId,
    SessionKey, SessionRequest, decode_c5_to_pc, decode_pc_to_c5, derive_conn_key,
    derive_session_key, encode_c5_to_pc, encode_pc_to_c5, validate_device_key, verify_handshake,
    verify_message,
};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../spec/v2/control_golden_vectors.json"
));

const KEY: &[u8] = b"FV2TESTKEYABCDEFGHJKMNPQRS";
const DEVICE: DeviceId = DeviceId([1, 2, 3, 4, 5, 6, 7, 8]);
const SESSION: SessionId = SessionId([0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8]);
const CONN_ID_1: u32 = 287_454_020;
const CONN_ID_2: u32 = 1_432_778_632;
const DATA_PORT: u16 = 47_532;

fn nonce(first: u8) -> Nonce {
    Nonce(std::array::from_fn(|i| first + i as u8))
}

struct Keys {
    session: SessionKey,
    conn1: ConnKey,
    conn2: ConnKey,
}

fn keys() -> Keys {
    let session = derive_session_key(KEY, &DEVICE, &SESSION);
    let conn1 = derive_conn_key(&session, &nonce(0x00), &nonce(0x10));
    let conn2 = derive_conn_key(&session, &nonce(0x20), &nonce(0x30));
    Keys {
        session,
        conn1,
        conn2,
    }
}

#[derive(Clone, Copy)]
enum Cred {
    None,
    Zero,
    DeviceKey,
    SessionKey,
    Conn1,
    Conn2,
}

enum Msg {
    Pc(PcToC5),
    C5(C5ToPc),
}

struct Case {
    name: &'static str,
    attempt: u8,
    txid: u32,
    msg: Msg,
    cred: Cred,
}

fn session(conn_id: u32, kind: RequestKind) -> Msg {
    Msg::Pc(PcToC5::Session(SessionRequest { conn_id, kind }))
}

fn handshake_request(mode: HandshakeMode, c5: u8, pc: u8, session_id: SessionId) -> Msg {
    Msg::Pc(PcToC5::Handshake(HandshakeRequest {
        mode,
        device_id: DEVICE,
        c5_nonce: nonce(c5),
        pc_nonce: nonce(pc),
        session_id,
        data_port: DATA_PORT,
        pc_name: "test-pc".into(),
    }))
}

fn accept(conn_id: u32) -> Msg {
    Msg::C5(C5ToPc::Handshake(HandshakeResponse {
        accepted: true,
        reason: ReasonCode::Ok,
        session_id: SESSION,
        conn_id,
        reason_text: String::new(),
    }))
}

fn discovery(c5: u8) -> Msg {
    Msg::C5(C5ToPc::Discovery {
        device_id: DEVICE,
        nonce: nonce(c5),
        active: false,
        name: "facial-c5".into(),
    })
}

fn cases() -> Vec<Case> {
    let case = |name, attempt, txid, msg, cred| Case {
        name,
        attempt,
        txid,
        msg,
        cred,
    };
    vec![
        case("discovery_1", 1, 7, discovery(0x00), Cred::None),
        case(
            "probe_any",
            1,
            1,
            Msg::Pc(PcToC5::Probe {
                device_filter: DeviceId([0; 8]),
            }),
            Cred::None,
        ),
        case(
            "handshake_key_request",
            1,
            1,
            handshake_request(HandshakeMode::Key, 0x00, 0x10, SessionId([0; 8])),
            Cred::DeviceKey,
        ),
        case("handshake_key_accept", 1, 1, accept(CONN_ID_1), Cred::Conn1),
        case(
            "handshake_reject_bad_proof",
            1,
            1,
            Msg::C5(C5ToPc::Handshake(HandshakeResponse {
                accepted: false,
                reason: ReasonCode::BadProof,
                session_id: SessionId([0; 8]),
                conn_id: 0,
                reason_text: "bad proof".into(),
            })),
            Cred::Zero,
        ),
        case(
            "ping_1",
            1,
            2,
            session(CONN_ID_1, RequestKind::Ping),
            Cred::Conn1,
        ),
        case(
            "pong_1",
            1,
            2,
            Msg::C5(C5ToPc::Pong {
                conn_id: CONN_ID_1,
                capture_state: CaptureState::Stopped,
                epoch: 0,
            }),
            Cred::Conn1,
        ),
        case(
            "start_1",
            1,
            3,
            session(CONN_ID_1, RequestKind::Start),
            Cred::Conn1,
        ),
        case(
            "start_1_retransmit",
            2,
            3,
            session(CONN_ID_1, RequestKind::Start),
            Cred::Conn1,
        ),
        case(
            "epoch_started_1",
            1,
            3,
            Msg::C5(C5ToPc::EpochStarted {
                conn_id: CONN_ID_1,
                request_type: ControlType::StartCapture,
                epoch: 0x1234,
            }),
            Cred::Conn1,
        ),
        case(
            "configure_1",
            1,
            4,
            session(CONN_ID_1, RequestKind::Configure(Vec::new())),
            Cred::Conn1,
        ),
        case(
            "nack_configure_1",
            1,
            4,
            Msg::C5(C5ToPc::Nack {
                conn_id: CONN_ID_1,
                request_type: ControlType::ConfigureCapture,
                reason: ReasonCode::Unsupported,
                reason_text: "not implemented".into(),
            }),
            Cred::Conn1,
        ),
        case(
            "stop_1",
            1,
            5,
            session(CONN_ID_1, RequestKind::Stop),
            Cred::Conn1,
        ),
        case(
            "ack_stop_1",
            1,
            5,
            Msg::C5(C5ToPc::Ack {
                conn_id: CONN_ID_1,
                request_type: ControlType::StopCapture,
                result: Vec::new(),
            }),
            Cred::Conn1,
        ),
        case("discovery_2", 1, 9, discovery(0x20), Cred::None),
        case(
            "handshake_session_request",
            1,
            1,
            handshake_request(HandshakeMode::Session, 0x20, 0x30, SESSION),
            Cred::SessionKey,
        ),
        case(
            "handshake_session_accept",
            1,
            1,
            accept(CONN_ID_2),
            Cred::Conn2,
        ),
        case(
            "ping_2",
            1,
            2,
            session(CONN_ID_2, RequestKind::Ping),
            Cred::Conn2,
        ),
    ]
}

fn vectors() -> serde_json::Value {
    serde_json::from_str(VECTORS).unwrap()
}

fn hex_of(json: &serde_json::Value, name: &str) -> Vec<u8> {
    let messages = json["messages"].as_array().unwrap();
    let entry = messages
        .iter()
        .find(|m| m["name"] == name)
        .unwrap_or_else(|| panic!("missing vector {name}"));
    hex::decode(entry["hex"].as_str().unwrap()).unwrap()
}

fn golden(name: &str) -> Vec<u8> {
    hex_of(&vectors(), name)
}

fn auth<'a>(cred: Cred, keys: &'a Keys) -> Auth<'a> {
    match cred {
        Cred::None => Auth::None,
        Cred::Zero => Auth::Zero,
        Cred::DeviceKey => Auth::Handshake(KEY),
        Cred::SessionKey => Auth::Handshake(keys.session.as_bytes()),
        Cred::Conn1 => Auth::Conn(&keys.conn1),
        Cred::Conn2 => Auth::Conn(&keys.conn2),
    }
}

fn encode(case: &Case, keys: &Keys) -> Vec<u8> {
    let a = auth(case.cred, keys);
    match &case.msg {
        Msg::Pc(m) => encode_pc_to_c5(m, case.attempt, case.txid, a).unwrap(),
        Msg::C5(m) => encode_c5_to_pc(m, case.attempt, case.txid, a).unwrap(),
    }
}

fn trailer_verifies(case: &Case, keys: &Keys, bytes: &[u8]) -> bool {
    match case.cred {
        Cred::None | Cred::Zero => true,
        Cred::DeviceKey => verify_handshake(bytes, KEY),
        Cred::SessionKey => verify_handshake(bytes, keys.session.as_bytes()),
        Cred::Conn1 => verify_message(bytes, &keys.conn1),
        Cred::Conn2 => verify_message(bytes, &keys.conn2),
    }
}

#[test]
fn derived_keys_match() {
    let json = vectors();
    let k = keys();
    assert_eq!(
        hex::encode(k.session.as_bytes()),
        json["derived"]["session_key_hex"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(k.conn1.as_bytes()),
        json["derived"]["conn_key_1_hex"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(k.conn2.as_bytes()),
        json["derived"]["conn_key_2_hex"].as_str().unwrap()
    );
}

#[test]
fn inputs_match_constants() {
    let json = vectors();
    let inputs = &json["inputs"];
    assert_eq!(inputs["key_utf8"].as_str().unwrap().as_bytes(), KEY);
    assert_eq!(inputs["conn_id_1"].as_u64().unwrap(), u64::from(CONN_ID_1));
    assert_eq!(inputs["conn_id_2"].as_u64().unwrap(), u64::from(CONN_ID_2));
    assert_eq!(inputs["data_port"].as_u64().unwrap(), u64::from(DATA_PORT));
    assert_eq!(
        inputs["device_id_hex"].as_str().unwrap(),
        hex::encode(DEVICE.0)
    );
    assert_eq!(
        inputs["session_id_hex"].as_str().unwrap(),
        hex::encode(SESSION.0)
    );
    assert_eq!(
        inputs["c5_nonce_2_hex"].as_str().unwrap(),
        hex::encode(nonce(0x20).0)
    );
    assert_eq!(
        inputs["pc_nonce_2_hex"].as_str().unwrap(),
        hex::encode(nonce(0x30).0)
    );
}

#[test]
fn every_vector_is_covered() {
    let json = vectors();
    let names: Vec<&str> = json["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    let covered: Vec<&str> = cases().iter().map(|c| c.name).collect();
    assert_eq!(names, covered);
}

#[test]
fn encode_decode_reencode_every_vector() {
    let k = keys();
    let json = vectors();
    for case in cases() {
        let golden = hex_of(&json, case.name);
        let encoded = encode(&case, &k);
        assert_eq!(
            hex::encode(&encoded),
            hex::encode(&golden),
            "encode {}",
            case.name
        );

        let (header, trailer, reencoded) = match &case.msg {
            Msg::Pc(expected) => {
                let d = decode_pc_to_c5(&golden)
                    .unwrap_or_else(|e| panic!("decode {}: {e}", case.name));
                assert_eq!(&d.message, expected, "{}", case.name);
                (
                    d.header,
                    d.trailer,
                    encode_pc_to_c5(
                        &d.message,
                        d.header.attempt,
                        d.header.txid,
                        auth(case.cred, &k),
                    ),
                )
            }
            Msg::C5(expected) => {
                let d = decode_c5_to_pc(&golden)
                    .unwrap_or_else(|e| panic!("decode {}: {e}", case.name));
                assert_eq!(&d.message, expected, "{}", case.name);
                (
                    d.header,
                    d.trailer,
                    encode_c5_to_pc(
                        &d.message,
                        d.header.attempt,
                        d.header.txid,
                        auth(case.cred, &k),
                    ),
                )
            }
        };
        assert_eq!(header.attempt, case.attempt, "{}", case.name);
        assert_eq!(header.txid, case.txid, "{}", case.name);
        assert_eq!(reencoded.unwrap(), golden, "re-encode {}", case.name);
        assert_eq!(
            trailer.is_some(),
            !matches!(case.cred, Cred::None),
            "{}",
            case.name
        );
        assert!(trailer_verifies(&case, &k, &golden), "verify {}", case.name);
    }
}

#[test]
fn header_flags_and_types() {
    let d = decode_c5_to_pc(&golden("pong_1")).unwrap();
    assert_eq!(
        (d.header.control_type, d.header.flags),
        (ControlType::Ping, 0x01)
    );
    let d = decode_c5_to_pc(&golden("handshake_reject_bad_proof")).unwrap();
    assert_eq!(d.header.flags, 0x03);
    assert_eq!(d.trailer, Some([0; 16]));
    let d = decode_pc_to_c5(&golden("handshake_session_request")).unwrap();
    assert_eq!(d.header.flags, 0x04);
    let d = decode_c5_to_pc(&golden("nack_configure_1")).unwrap();
    assert_eq!(
        (d.header.control_type, d.header.flags),
        (ControlType::Nack, 0x03)
    );
}

#[test]
fn wrong_credentials_do_not_verify() {
    let k = keys();
    let req = golden("handshake_key_request");
    assert!(verify_handshake(&req, KEY));
    assert!(!verify_handshake(&req, b"FV2TESTKEYABCDEFGHJKMNPQRT"));
    assert!(!verify_handshake(&req, k.session.as_bytes()));
    let session_req = golden("handshake_session_request");
    assert!(!verify_handshake(&session_req, KEY));

    // Connection 1 packets fail under connection 2's key and vice versa.
    assert!(!verify_message(&golden("ping_1"), &k.conn2));
    assert!(!verify_message(&golden("ping_2"), &k.conn1));
    assert!(!verify_message(&golden("handshake_key_accept"), &k.conn2));

    // Message packets do not verify under the handshake label, even with the conn key bytes.
    for name in ["ping_1", "pong_1", "start_1", "handshake_key_accept"] {
        assert!(
            !verify_handshake(&golden(name), k.conn1.as_bytes()),
            "{name}"
        );
    }
    // Handshake requests do not verify as messages.
    assert!(!verify_message(&req, &k.conn1));

    // A rejected response carries a zero trailer and verifies under no key.
    let reject = golden("handshake_reject_bad_proof");
    assert!(!verify_message(&reject, &k.conn1));
    assert!(!verify_message(&reject, &k.conn2));
}

#[test]
fn every_tamper_of_ping_fails() {
    let k = keys();
    let ping = golden("ping_1");
    assert!(verify_message(&ping, &k.conn1));
    for index in 0..ping.len() {
        let mut bad = ping.clone();
        bad[index] ^= 0x01;
        let accepted = decode_pc_to_c5(&bad).is_ok() && verify_message(&bad, &k.conn1);
        assert!(!accepted, "tamper at byte {index} was accepted");
    }
    // Truncation and extension of otherwise intact packets never verify.
    assert!(!verify_message(&ping[..ping.len() - 1], &k.conn1));
    assert!(!verify_message(&[], &k.conn1));
    assert!(!verify_message(&ping[..27], &k.conn1));
}

#[test]
fn decode_rejects_malformed_framing() {
    let ping = golden("ping_1");
    assert_eq!(decode_pc_to_c5(&ping[..11]), Err(ControlError::TooShort));
    assert!(matches!(
        decode_pc_to_c5(&ping[..ping.len() - 1]),
        Err(ControlError::BadLength { .. })
    ));
    let mut extra = ping.clone();
    extra.push(0);
    assert!(matches!(
        decode_pc_to_c5(&extra),
        Err(ControlError::BadLength { .. })
    ));

    let mut bad = ping.clone();
    bad[0] ^= 1;
    assert!(matches!(
        decode_pc_to_c5(&bad),
        Err(ControlError::BadMagic(_))
    ));

    let mut bad = ping.clone();
    bad[2] = 1;
    assert_eq!(decode_pc_to_c5(&bad), Err(ControlError::BadVersion(1)));

    let mut bad = ping.clone();
    bad[3] = 0x7f;
    assert_eq!(decode_pc_to_c5(&bad), Err(ControlError::UnknownType(0x7f)));

    let mut bad = ping.clone();
    bad[4] |= 0x08;
    assert!(matches!(
        decode_pc_to_c5(&bad),
        Err(ControlError::BadFlags { .. })
    ));

    let mut bad = ping.clone();
    bad[5] = 0;
    assert_eq!(decode_pc_to_c5(&bad), Err(ControlError::ZeroAttempt));

    let mut bad = ping.clone();
    bad[10..12].copy_from_slice(&97u16.to_le_bytes());
    assert_eq!(decode_pc_to_c5(&bad), Err(ControlError::BodyTooLong(97)));

    // PROBE must not carry a trailer; a trailer on DISCOVERY is also a length error.
    let mut probe = golden("probe_any");
    probe.extend_from_slice(&[0; 16]);
    assert!(matches!(
        decode_pc_to_c5(&probe),
        Err(ControlError::BadLength { .. })
    ));
}

#[test]
fn decode_rejects_wrong_direction() {
    for name in ["ping_1", "start_1", "probe_any", "handshake_key_request"] {
        assert!(
            decode_c5_to_pc(&golden(name)).is_err(),
            "{name} decoded as C5 message"
        );
    }
    for name in [
        "discovery_1",
        "pong_1",
        "ack_stop_1",
        "nack_configure_1",
        "epoch_started_1",
        "handshake_key_accept",
    ] {
        assert!(
            decode_pc_to_c5(&golden(name)).is_err(),
            "{name} decoded as PC message"
        );
    }
    assert!(matches!(
        decode_pc_to_c5(&golden("discovery_1")),
        Err(ControlError::WrongDirection(_))
    ));
}

#[test]
fn decode_rejects_bad_bodies() {
    // Body longer than the type needs: PING with an extra body byte (re-framed with a longer body).
    let mut long_ping = golden("ping_1");
    long_ping.insert(16, 0);
    long_ping[10] = 5;
    assert!(matches!(
        decode_pc_to_c5(&long_ping),
        Err(ControlError::BadBody(_))
    ));

    // Handshake with data_port 0.
    let mut hs = golden("handshake_key_request");
    hs[12 + 48] = 0;
    hs[12 + 49] = 0;
    assert!(matches!(
        decode_pc_to_c5(&hs),
        Err(ControlError::BadBody(_))
    ));

    // Key-mode handshake with a nonzero session id.
    let mut hs = golden("handshake_key_request");
    hs[12 + 40] = 1;
    assert!(matches!(
        decode_pc_to_c5(&hs),
        Err(ControlError::BadBody(_))
    ));

    // Discovery `active` outside 0/1.
    let mut disc = golden("discovery_1");
    disc[12 + 24] = 2;
    assert!(matches!(
        decode_c5_to_pc(&disc),
        Err(ControlError::BadBody(_))
    ));

    // Accepted flag disagrees with the NACK flag.
    let mut resp = golden("handshake_key_accept");
    resp[12] = 0;
    assert!(matches!(
        decode_c5_to_pc(&resp),
        Err(ControlError::BadBody(_))
    ));

    // Unknown reason code and capture state.
    let mut nack = golden("nack_configure_1");
    nack[12 + 5] = 99;
    assert!(matches!(
        decode_c5_to_pc(&nack),
        Err(ControlError::BadBody(_))
    ));
    let mut pong = golden("pong_1");
    pong[12 + 4] = 9;
    assert!(matches!(
        decode_c5_to_pc(&pong),
        Err(ControlError::BadBody(_))
    ));
}

/// Builds a DISCOVERY datagram with a raw name field.
fn raw_discovery(name_len_field: u8, name: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&DEVICE.0);
    body.extend_from_slice(&nonce(0).0);
    body.push(0);
    body.push(name_len_field);
    body.extend_from_slice(name);
    let mut out = vec![0x43, 0xc5, 2, 0x20, 0, 1, 7, 0, 0, 0];
    out.extend_from_slice(&(body.len() as u16).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

#[test]
fn decode_rejects_bad_strings() {
    assert!(decode_c5_to_pc(&raw_discovery(3, b"abc")).is_ok());
    assert!(decode_c5_to_pc(&raw_discovery(32, &[b'a'; 32])).is_ok());
    assert!(matches!(
        decode_c5_to_pc(&raw_discovery(33, &[b'a'; 33])),
        Err(ControlError::StringTooLong {
            max: 32,
            actual: 33
        })
    ));
    // Length byte longer than the remaining body.
    assert!(matches!(
        decode_c5_to_pc(&raw_discovery(5, b"abc")),
        Err(ControlError::BadBody(_))
    ));
    // Trailing bytes after the string.
    assert!(matches!(
        decode_c5_to_pc(&raw_discovery(2, b"abc")),
        Err(ControlError::BadBody(_))
    ));
    // Invalid UTF-8.
    assert_eq!(
        decode_c5_to_pc(&raw_discovery(2, &[0xff, 0xfe])),
        Err(ControlError::InvalidUtf8)
    );
}

#[test]
fn encode_rejects_mismatched_auth_and_limits() {
    let k = keys();
    let ping = PcToC5::Session(SessionRequest {
        conn_id: 1,
        kind: RequestKind::Ping,
    });
    let probe = PcToC5::Probe {
        device_filter: DeviceId([0; 8]),
    };
    let Msg::Pc(hs) = handshake_request(HandshakeMode::Key, 0, 0x10, SessionId([0; 8])) else {
        unreachable!()
    };

    for a in [Auth::None, Auth::Zero, Auth::Handshake(KEY)] {
        assert_eq!(
            encode_pc_to_c5(&ping, 1, 2, a),
            Err(ControlError::AuthMismatch)
        );
    }
    for a in [Auth::Zero, Auth::Handshake(KEY), Auth::Conn(&k.conn1)] {
        assert_eq!(
            encode_pc_to_c5(&probe, 1, 1, a),
            Err(ControlError::AuthMismatch)
        );
    }
    for a in [Auth::None, Auth::Zero, Auth::Conn(&k.conn1)] {
        assert_eq!(
            encode_pc_to_c5(&hs, 1, 1, a),
            Err(ControlError::AuthMismatch)
        );
    }

    let accepted = C5ToPc::Handshake(HandshakeResponse {
        accepted: true,
        reason: ReasonCode::Ok,
        session_id: SESSION,
        conn_id: 1,
        reason_text: String::new(),
    });
    let rejected = C5ToPc::Handshake(HandshakeResponse {
        accepted: false,
        reason: ReasonCode::BadProof,
        session_id: SessionId([0; 8]),
        conn_id: 0,
        reason_text: String::new(),
    });
    let pong = C5ToPc::Pong {
        conn_id: 1,
        capture_state: CaptureState::Running,
        epoch: 1,
    };
    let discovery = C5ToPc::Discovery {
        device_id: DEVICE,
        nonce: nonce(0),
        active: true,
        name: String::new(),
    };
    assert_eq!(
        encode_c5_to_pc(&accepted, 1, 1, Auth::Zero),
        Err(ControlError::AuthMismatch)
    );
    assert_eq!(
        encode_c5_to_pc(&rejected, 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::AuthMismatch)
    );
    assert_eq!(
        encode_c5_to_pc(&pong, 1, 1, Auth::None),
        Err(ControlError::AuthMismatch)
    );
    assert_eq!(
        encode_c5_to_pc(&discovery, 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::AuthMismatch)
    );

    // Attempt zero.
    assert_eq!(
        encode_pc_to_c5(&ping, 0, 2, Auth::Conn(&k.conn1)),
        Err(ControlError::ZeroAttempt)
    );

    // Over-long strings.
    let long_name = C5ToPc::Discovery {
        device_id: DEVICE,
        nonce: nonce(0),
        active: false,
        name: "a".repeat(33),
    };
    assert!(matches!(
        encode_c5_to_pc(&long_name, 1, 1, Auth::None),
        Err(ControlError::StringTooLong { .. })
    ));
    let long_reason = C5ToPc::Nack {
        conn_id: 1,
        request_type: ControlType::StartCapture,
        reason: ReasonCode::Busy,
        reason_text: "a".repeat(49),
    };
    assert!(matches!(
        encode_c5_to_pc(&long_reason, 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::StringTooLong {
            max: 48,
            actual: 49
        })
    ));
    let PcToC5::Handshake(mut long_pc) = hs else {
        unreachable!()
    };
    long_pc.pc_name = "é".repeat(17); // 34 bytes
    assert!(matches!(
        encode_pc_to_c5(&PcToC5::Handshake(long_pc), 1, 1, Auth::Handshake(KEY)),
        Err(ControlError::StringTooLong {
            max: 32,
            actual: 34
        })
    ));

    // Oversized body: 4 + 93 = 97 bytes.
    let big = PcToC5::Session(SessionRequest {
        conn_id: 1,
        kind: RequestKind::Configure(vec![0; 93]),
    });
    assert_eq!(
        encode_pc_to_c5(&big, 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::BodyTooLong(97))
    );
    let max = PcToC5::Session(SessionRequest {
        conn_id: 1,
        kind: RequestKind::Configure(vec![0; 92]),
    });
    assert!(encode_pc_to_c5(&max, 1, 1, Auth::Conn(&k.conn1)).is_ok());
}

#[test]
fn key_validation_and_debug_redaction() {
    assert!(validate_device_key(&[0; 15]).is_err());
    assert!(validate_device_key(&[0; 16]).is_ok());
    assert!(validate_device_key(&[0; 64]).is_ok());
    assert!(validate_device_key(&[0; 65]).is_err());
    assert!(validate_device_key(KEY).is_ok());

    let k = keys();
    for text in [format!("{:?}", k.session), format!("{:?}", k.conn1)] {
        assert!(!text.contains(&hex::encode(k.session.as_bytes())[..8]));
        assert!(!text.contains('['));
    }
    assert_eq!(
        SessionKey::from_bytes(*k.session.as_bytes()).as_bytes(),
        k.session.as_bytes()
    );
}

#[test]
fn enum_conversions() {
    for value in 0..=8u8 {
        assert_eq!(ReasonCode::try_from(value).unwrap() as u8, value);
    }
    assert!(ReasonCode::try_from(9).is_err());
    for value in 0..=4u8 {
        assert_eq!(CaptureState::try_from(value).unwrap() as u8, value);
    }
    assert!(CaptureState::try_from(5).is_err());
    for value in [
        0x02u8, 0x03, 0x04, 0x05, 0x06, 0x20, 0x21, 0x22, 0x23, 0x80, 0x81, 0x82,
    ] {
        assert_eq!(ControlType::try_from(value).unwrap() as u8, value);
    }
    for value in [0x00u8, 0x01, 0x07, 0x24, 0x83] {
        assert!(ControlType::try_from(value).is_err());
    }
}
