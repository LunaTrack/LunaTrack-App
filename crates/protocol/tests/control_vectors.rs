use protocol::data::{PAYLOAD_BYTES, RECORD_BYTES};
use protocol::{
    Auth, C2S, CaptureState, ConfigEntry, ConfigOp, Configure, ConnKey, ControlError, ControlType,
    DataRecord, DeviceAction, DeviceId, DeviceInfo, EndingReason, Event, HandshakeMode,
    HandshakeRequest, HandshakeResponse, LOG_PART_MORE, LogArea, LogChunk, LogLevel, LogLine,
    LogRead, LogRecord, LogSource, Nonce, PARAM_WILDCARD, ReasonCode, RequestKind, S2C,
    SessionEntry, SessionId, SessionKey, SessionPage, SessionRequest, StatusResult, TARGET_GLOBAL,
    UpdateBegin, UpdateError, UpdateState, UpdateStatus, UpdateTicket, capture_param, decode_c2s,
    decode_s2c, decrypt_record, derive_conn_key, derive_data_key, derive_session_key, device_param,
    encode_c2s, encode_record, encode_s2c, encrypt_record, parse_records, validate_device_key,
    verify_handshake, verify_message,
};
use sha2::{Digest, Sha256};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../spec/v2/control_golden_vectors.json"
));

const RECORD_VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../spec/v2/golden_vectors.json"
));

// Fixed inputs shared with `spec/v2/control_golden_vectors.json`.
const KEY: &[u8] = b"FV2TESTKEYABCDEFGHJKMNPQRS";
const DEVICE: DeviceId = DeviceId([1, 2, 3, 4, 5, 6, 7, 8]);
const SESSION: SessionId = SessionId([0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8]);
const CONN_ID_1: u32 = 287_454_020;
const CONN_ID_2: u32 = 1_432_778_632;
const DATA_PORT: u16 = 47_532;

/// The 300-byte C5 warning of the `log_part_*` vectors: A to Z, repeated.
fn long_line() -> Vec<u8> {
    (0..300u32).map(|i| b'A' + (i % 26) as u8).collect()
}

/// The recording chunk of `log_data_1` and `ack_log_read_1`: boot 12, one LINE
/// record (C5 warning at 4567 ms), the whole area.
fn recording_chunk() -> LogChunk {
    let text = b"wifi: beacon timeout";
    let mut record = vec![(12 + text.len()) as u8, 0, 1, 0];
    record.extend_from_slice(&4567u32.to_le_bytes());
    record.extend_from_slice(&[0, 1, 0, 0]);
    record.extend_from_slice(text);

    LogChunk {
        area: LogArea::Recording,
        end: true,
        generation: 12,
        offset: 0,
        total: record.len() as u32,
        data: record,
    }
}

/// A 16-byte nonce counting up from `first`, matching the vector generator.
fn nonce(first: u8) -> Nonce {
    Nonce(std::array::from_fn(|i| first + i as u8))
}

struct Keys {
    session: SessionKey,
    conn1: ConnKey,
    conn2: ConnKey,
}

/// Derives the session key and both connection keys used by the vectors.
fn keys() -> Keys {
    let session = derive_session_key(KEY, &DEVICE, &SESSION);

    // Connections 1 and 2 differ only in the nonces mixed into the key.
    let conn1 = derive_conn_key(&session, &nonce(0x00), &nonce(0x10));
    let conn2 = derive_conn_key(&session, &nonce(0x20), &nonce(0x30));

    Keys {
        session,
        conn1,
        conn2,
    }
}

/// Which credential signs a vector.
#[derive(Clone, Copy)]
enum Cred {
    None,
    Zero,
    DeviceKey,
    SessionKey,
    Conn1,
    Conn2,
}

/// A typed message tagged with its direction.
enum Msg {
    /// A client-to-server message (PC to C5).
    C2s(C2S),

    /// A server-to-client message (C5 to PC).
    S2c(S2C),
}

/// One golden vector: the typed message and how it must be framed and signed.
struct Case {
    name: &'static str,
    attempt: u8,
    txid: u32,
    msg: Msg,
    cred: Cred,
}

fn session(conn_id: u32, kind: RequestKind) -> Msg {
    Msg::C2s(C2S::Session(SessionRequest { conn_id, kind }))
}

/// A handshake request; the session-mode vector also asks for encryption.
fn handshake_request(mode: HandshakeMode, c5: u8, pc: u8, session_id: SessionId) -> Msg {
    Msg::C2s(C2S::Handshake(HandshakeRequest {
        mode,
        device_id: DEVICE,
        c5_nonce: nonce(c5),
        pc_nonce: nonce(pc),
        session_id,
        data_port: DATA_PORT,
        pc_name: "test-pc".into(),
        encrypt_data: mode == HandshakeMode::Session,
        takeover: false,
    }))
}

fn accept(conn_id: u32, data_flags: u8) -> Msg {
    Msg::S2c(S2C::Handshake(HandshakeResponse {
        accepted: true,
        reason: ReasonCode::Ok,
        session_id: SESSION,
        conn_id,
        data_flags,
        reason_text: String::new(),
    }))
}

/// Camera 2 set to manual exposure of 8 ms with gain 2x, in request form; the
/// reply form carries the exposure rounded to whole rows.
fn camera_2_exposure(exposure_us: i32) -> Configure {
    Configure {
        op: ConfigOp::Set,
        entries: vec![
            ConfigEntry::numeric(capture_param::AEC_ENABLE, 2, 0),
            ConfigEntry::numeric(capture_param::EXPOSURE_US, 2, exposure_us),
            ConfigEntry::numeric(capture_param::GAIN, 2, 32),
        ],
    }
}

fn discovery(c5: u8) -> Msg {
    Msg::S2c(S2C::Discovery {
        device_id: DEVICE,
        nonce: nonce(c5),
        active: false,
        name: "facial-c5".into(),
    })
}

fn cases() -> Vec<Case> {
    // Short constructor so the table below stays one entry per vector.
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
            Msg::C2s(C2S::Probe {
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
        case(
            "handshake_key_accept",
            1,
            1,
            accept(CONN_ID_1, 0),
            Cred::Conn1,
        ),
        case(
            "handshake_reject_bad_proof",
            1,
            1,
            Msg::S2c(S2C::Handshake(HandshakeResponse {
                accepted: false,
                reason: ReasonCode::BadProof,
                session_id: SessionId([0; 8]),
                conn_id: 0,
                data_flags: 0,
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
            Msg::S2c(S2C::Pong {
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
            Msg::S2c(S2C::EpochStarted {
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
            session(
                CONN_ID_1,
                RequestKind::ConfigureCapture(camera_2_exposure(8000)),
            ),
            Cred::Conn1,
        ),
        case(
            "ack_configure_1",
            1,
            4,
            Msg::S2c(S2C::Ack {
                conn_id: CONN_ID_1,
                request_type: ControlType::ConfigureCapture,
                result: camera_2_exposure(7963).encode().unwrap(),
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
            Msg::S2c(S2C::Ack {
                conn_id: CONN_ID_1,
                request_type: ControlType::StopCapture,
                result: Vec::new(),
            }),
            Cred::Conn1,
        ),
        case(
            "configure_device_1",
            1,
            6,
            session(
                CONN_ID_1,
                RequestKind::ConfigureDevice(Configure {
                    op: ConfigOp::Set,
                    entries: vec![ConfigEntry::numeric(
                        device_param::DATA_ENCRYPTION,
                        TARGET_GLOBAL,
                        0,
                    )],
                }),
            ),
            Cred::Conn1,
        ),
        case(
            "nack_configure_device_1",
            1,
            6,
            Msg::S2c(S2C::Nack {
                conn_id: CONN_ID_1,
                request_type: ControlType::ConfigureDevice,
                reason: ReasonCode::Denied,
                detail: 0,
                reason_text: "confirmation required".into(),
            }),
            Cred::Conn1,
        ),
        case(
            "log_1",
            1,
            1,
            Msg::S2c(S2C::Log(LogLine {
                conn_id: CONN_ID_1,
                source: LogSource::Ag32,
                level: LogLevel::Info,
                dropped: 0,
                uptime_ms: 123_456,
                part: 0,
                text: b"camera 2 configured".to_vec(),
            })),
            Cred::Conn1,
        ),
        case(
            "event_1",
            1,
            2,
            Msg::S2c(S2C::Event {
                conn_id: CONN_ID_1,
                event: Event::Ag32Rebooted {
                    boot_id: 0xdead_beef,
                    reset_cause: 1,
                },
            }),
            Cred::Conn1,
        ),
        case(
            "log_part_0",
            1,
            3,
            Msg::S2c(S2C::Log(LogLine {
                conn_id: CONN_ID_1,
                source: LogSource::C5,
                level: LogLevel::Warning,
                dropped: 0,
                uptime_ms: 200_000,
                part: LOG_PART_MORE,
                text: long_line()[..242].to_vec(),
            })),
            Cred::Conn1,
        ),
        case(
            "log_part_1",
            1,
            4,
            Msg::S2c(S2C::Log(LogLine {
                conn_id: CONN_ID_1,
                source: LogSource::C5,
                level: LogLevel::Warning,
                dropped: 0,
                uptime_ms: 200_000,
                part: 1,
                text: long_line()[242..].to_vec(),
            })),
            Cred::Conn1,
        ),
        case(
            "log_data_1",
            1,
            5,
            Msg::S2c(S2C::LogData {
                conn_id: CONN_ID_1,
                chunk: recording_chunk(),
            }),
            Cred::Conn1,
        ),
        case(
            "log_read_1",
            1,
            7,
            session(
                CONN_ID_1,
                RequestKind::LogRead(LogRead {
                    area: LogArea::Recording,
                    generation: 12,
                    offset: 0,
                }),
            ),
            Cred::Conn1,
        ),
        case(
            "ack_log_read_1",
            1,
            7,
            Msg::S2c(S2C::Ack {
                conn_id: CONN_ID_1,
                request_type: ControlType::LogRead,
                result: recording_chunk().encode().unwrap(),
            }),
            Cred::Conn1,
        ),
        case(
            "log_delivered_1",
            1,
            8,
            session(
                CONN_ID_1,
                RequestKind::DeviceAction(DeviceAction::LogDelivered {
                    area: LogArea::Recording,
                    generation: 12,
                }),
            ),
            Cred::Conn1,
        ),
        case(
            "disconnect_1",
            1,
            9,
            session(CONN_ID_1, RequestKind::Disconnect),
            Cred::Conn1,
        ),
        case(
            "ack_disconnect_1",
            1,
            9,
            Msg::S2c(S2C::Ack {
                conn_id: CONN_ID_1,
                request_type: ControlType::Disconnect,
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
            accept(CONN_ID_2, 1),
            Cred::Conn2,
        ),
        case(
            "ping_2",
            1,
            2,
            session(CONN_ID_2, RequestKind::Ping),
            Cred::Conn2,
        ),
        case(
            "save_2",
            1,
            3,
            session(
                CONN_ID_2,
                RequestKind::ConfigureCapture(Configure {
                    op: ConfigOp::Save,
                    entries: vec![
                        ConfigEntry::numeric(PARAM_WILDCARD, 2, 0),
                        ConfigEntry::numeric(capture_param::ROI_X, 1, 0),
                    ],
                }),
            ),
            Cred::Conn2,
        ),
        case(
            "ack_save_2",
            1,
            3,
            Msg::S2c(S2C::Ack {
                conn_id: CONN_ID_2,
                request_type: ControlType::ConfigureCapture,
                result: vec![ConfigOp::Save as u8, 0],
            }),
            Cred::Conn2,
        ),
        case(
            "handshake_reject_in_use",
            1,
            1,
            Msg::S2c(S2C::Handshake(HandshakeResponse {
                accepted: false,
                reason: ReasonCode::InUse,
                session_id: SessionId([0; 8]),
                conn_id: 0,
                data_flags: 0,
                reason_text: "test-pc".into(),
            })),
            Cred::Zero,
        ),
        case(
            "handshake_takeover_request",
            1,
            1,
            Msg::C2s(C2S::Handshake(HandshakeRequest {
                mode: HandshakeMode::Key,
                device_id: DEVICE,
                c5_nonce: nonce(0x40),
                pc_nonce: nonce(0x50),
                session_id: SessionId([0; 8]),
                data_port: DATA_PORT,
                pc_name: "other-pc".into(),
                encrypt_data: false,
                takeover: true,
            })),
            Cred::DeviceKey,
        ),
        case(
            "event_connection_ending_2",
            1,
            1,
            Msg::S2c(S2C::Event {
                conn_id: CONN_ID_2,
                event: Event::ConnectionEnding {
                    reason: 1,
                    pc_name: "other-pc".into(),
                },
            }),
            Cred::Conn2,
        ),
    ]
}

/// The parsed golden vector file.
fn vectors() -> serde_json::Value {
    serde_json::from_str(VECTORS).unwrap()
}

/// Decodes the named vector's hex into bytes.
fn hex_of(json: &serde_json::Value, name: &str) -> Vec<u8> {
    let messages = json["messages"].as_array().unwrap();
    let entry = messages
        .iter()
        .find(|m| m["name"] == name)
        .unwrap_or_else(|| panic!("missing vector {name}"));
    hex::decode(entry["hex"].as_str().unwrap()).unwrap()
}

/// Bytes of the named golden vector.
fn golden(name: &str) -> Vec<u8> {
    hex_of(&vectors(), name)
}

/// Maps a vector's credential to the encoder's `Auth` choice.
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

/// Encodes a case with the crate under test, dispatching on direction.
fn encode(case: &Case, keys: &Keys) -> Vec<u8> {
    let a = auth(case.cred, keys);

    match &case.msg {
        Msg::C2s(m) => encode_c2s(m, case.attempt, case.txid, a).unwrap(),

        Msg::S2c(m) => encode_s2c(m, case.attempt, case.txid, a).unwrap(),
    }
}

/// Checks a case's trailer with the verifier that matches its credential.
fn trailer_verifies(case: &Case, keys: &Keys, bytes: &[u8]) -> bool {
    match case.cred {
        Cred::None | Cred::Zero => true,
        Cred::DeviceKey => verify_handshake(bytes, KEY),
        Cred::SessionKey => verify_handshake(bytes, keys.session.as_bytes()),
        Cred::Conn1 => verify_message(bytes, &keys.conn1),
        Cred::Conn2 => verify_message(bytes, &keys.conn2),
    }
}

// Checks that session and connection key derivation reproduces the golden keys.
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

    assert_eq!(
        hex::encode(derive_data_key(&k.conn2).as_bytes()),
        json["derived"]["data_key_2_hex"].as_str().unwrap()
    );
}

// Checks that the test constants and the vector file describe the same inputs,
// so a drifting constant cannot silently weaken the other tests.
#[test]
fn inputs_match_constants() {
    let json = vectors();
    let inputs = &json["inputs"];

    // Scalars first, then the byte-array inputs compared as hex.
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

// Checks that the two LOG parts join into the whole line, and that the pushed
// and the read chunk carry the same record stream.
#[test]
fn log_parts_join_and_chunks_parse() {
    let parts: Vec<LogLine> = ["log_part_0", "log_part_1"]
        .iter()
        .map(|name| match decode_s2c(&golden(name)).unwrap().message {
            S2C::Log(line) => line,
            other => panic!("{name} is {other:?}"),
        })
        .collect();

    // Part 0 says more follows, the last part does not.
    assert!(parts[0].more_parts() && parts[0].part_index() == 0);
    assert!(!parts[1].more_parts() && parts[1].part_index() == 1);
    assert_eq!(parts.concat_text(), long_line());

    // LOG_DATA and the LOG_READ result decode to the same chunk.
    let pushed = match decode_s2c(&golden("log_data_1")).unwrap().message {
        S2C::LogData { chunk, .. } => chunk,
        other => panic!("log_data_1 is {other:?}"),
    };
    let read = match decode_s2c(&golden("ack_log_read_1")).unwrap().message {
        S2C::Ack { result, .. } => LogChunk::decode(&result).unwrap(),
        other => panic!("ack_log_read_1 is {other:?}"),
    };
    assert_eq!(pushed, read);

    // Its one record is the C5 warning.
    let (records, used) = parse_records(&pushed.data);
    assert_eq!(used, pushed.data.len());
    assert!(
        matches!(&records[..], [LogRecord::Line { uptime_ms: 4567, text, .. }] if text == "wifi: beacon timeout")
    );
}

/// Joins the texts of LOG parts, as a client does before decoding them.
trait ConcatText {
    fn concat_text(&self) -> Vec<u8>;
}

impl ConcatText for Vec<LogLine> {
    fn concat_text(&self) -> Vec<u8> {
        self.iter()
            .flat_map(|line| line.text.iter().copied())
            .collect()
    }
}

// Checks that the case table covers every golden vector, in file order.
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

// For every vector: encode matches the golden bytes, decode yields the typed
// message, re-encode round-trips, and the trailer verifies.
#[test]
fn encode_decode_reencode_every_vector() {
    let k = keys();
    let json = vectors();
    for case in cases() {
        let golden = hex_of(&json, case.name);
        let encoded = encode(&case, &k);

        // Encoding the typed message must reproduce the golden bytes exactly.
        assert_eq!(
            hex::encode(&encoded),
            hex::encode(&golden),
            "encode {}",
            case.name
        );

        // Decoding the golden bytes must give back the typed message, and
        // re-encoding the decoded message must give back the golden bytes.
        let (header, trailer, reencoded) = match &case.msg {
            // Client-to-server vectors.
            Msg::C2s(expected) => {
                let d = decode_c2s(&golden).unwrap_or_else(|e| panic!("decode {}: {e}", case.name));
                assert_eq!(&d.message, expected, "{}", case.name);
                (
                    d.header,
                    d.trailer,
                    encode_c2s(
                        &d.message,
                        d.header.attempt,
                        d.header.txid,
                        auth(case.cred, &k),
                    ),
                )
            }

            // Server-to-client vectors.
            Msg::S2c(expected) => {
                let d = decode_s2c(&golden).unwrap_or_else(|e| panic!("decode {}: {e}", case.name));
                assert_eq!(&d.message, expected, "{}", case.name);
                (
                    d.header,
                    d.trailer,
                    encode_s2c(
                        &d.message,
                        d.header.attempt,
                        d.header.txid,
                        auth(case.cred, &k),
                    ),
                )
            }
        };

        // Header fields, re-encoding, trailer presence and trailer validity.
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

// Checks header type and flag values for representative responses and requests.
#[test]
fn header_flags_and_types() {
    // Responses set the RESPONSE flag; a PONG reuses the PING type.
    let d = decode_s2c(&golden("pong_1")).unwrap();
    assert_eq!(
        (d.header.control_type, d.header.flags),
        (ControlType::Ping, 0x01)
    );

    // A rejected handshake adds NACK and carries an all-zero trailer.
    let d = decode_s2c(&golden("handshake_reject_bad_proof")).unwrap();
    assert_eq!(d.header.flags, 0x03);
    assert_eq!(d.trailer, Some([0; 16]));

    // Session mode is signalled by the MODE flag, encryption by ENCRYPT_DATA.
    let d = decode_c2s(&golden("handshake_session_request")).unwrap();
    assert_eq!(d.header.flags, 0x0C);

    // A takeover request sets only the TAKEOVER flag on a key-mode handshake.
    let d = decode_c2s(&golden("handshake_takeover_request")).unwrap();
    assert_eq!(d.header.flags, 0x10);

    // A NACK carries RESPONSE and NACK.
    let d = decode_s2c(&golden("nack_configure_device_1")).unwrap();
    assert_eq!(
        (d.header.control_type, d.header.flags),
        (ControlType::Nack, 0x03)
    );

    // LOG, LOG_DATA and EVENT are unsolicited: no flags.
    for name in ["log_1", "event_1", "log_part_0", "log_part_1", "log_data_1"] {
        assert_eq!(decode_s2c(&golden(name)).unwrap().header.flags, 0, "{name}");
    }
}

// Checks that trailers verify only under the exact key and label that produced them.
#[test]
fn wrong_credentials_do_not_verify() {
    let k = keys();
    let req = golden("handshake_key_request");

    // Handshake requests verify only under the credential that signed them.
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

// Checks that no single-bit change to a signed PING is both decodable and verifiable,
// and that truncated or empty input never verifies.
#[test]
fn every_tamper_of_ping_fails() {
    let k = keys();
    let ping = golden("ping_1");
    assert!(verify_message(&ping, &k.conn1));

    // Flipping any single bit must break either decoding or verification.
    for index in 0..ping.len() {
        let mut bad = ping.clone();
        bad[index] ^= 0x01;
        let accepted = decode_c2s(&bad).is_ok() && verify_message(&bad, &k.conn1);
        assert!(!accepted, "tamper at byte {index} was accepted");
    }

    // Truncation and extension of otherwise intact packets never verify.
    assert!(!verify_message(&ping[..ping.len() - 1], &k.conn1));
    assert!(!verify_message(&[], &k.conn1));
    assert!(!verify_message(&ping[..27], &k.conn1));
}

// Checks each framing rule (length, magic, version, type, flags, attempt, body
// length, trailer presence) rejects with its own typed error.
#[test]
fn decode_rejects_malformed_framing() {
    let ping = golden("ping_1");

    // Length: shorter than the header, one byte short, one byte long.
    assert_eq!(decode_c2s(&ping[..11]), Err(ControlError::TooShort));
    assert!(matches!(
        decode_c2s(&ping[..ping.len() - 1]),
        Err(ControlError::BadLength { .. })
    ));
    let mut extra = ping.clone();
    extra.push(0);
    assert!(matches!(
        decode_c2s(&extra),
        Err(ControlError::BadLength { .. })
    ));

    // Header fields, one defect at a time, in validation order.
    let mut bad = ping.clone();
    bad[0] ^= 1;
    assert!(matches!(decode_c2s(&bad), Err(ControlError::BadMagic(_))));

    let mut bad = ping.clone();
    bad[2] = 1;
    assert_eq!(decode_c2s(&bad), Err(ControlError::BadVersion(1)));

    let mut bad = ping.clone();
    bad[3] = 0x7f;
    assert_eq!(decode_c2s(&bad), Err(ControlError::UnknownType(0x7f)));

    let mut bad = ping.clone();
    bad[4] |= 0x08;
    assert!(matches!(
        decode_c2s(&bad),
        Err(ControlError::BadFlags { .. })
    ));

    let mut bad = ping.clone();
    bad[5] = 0;
    assert_eq!(decode_c2s(&bad), Err(ControlError::ZeroAttempt));

    let mut bad = ping.clone();
    bad[10..12].copy_from_slice(&257u16.to_le_bytes());
    assert_eq!(decode_c2s(&bad), Err(ControlError::BodyTooLong(257)));

    // PROBE must not carry a trailer; a trailer on DISCOVERY is also a length error.
    let mut probe = golden("probe_any");
    probe.extend_from_slice(&[0; 16]);
    assert!(matches!(
        decode_c2s(&probe),
        Err(ControlError::BadLength { .. })
    ));
}

// Checks that each decoder refuses the other side's message types.
#[test]
fn decode_rejects_wrong_direction() {
    // Client messages must not decode as server messages.
    for name in [
        "ping_1",
        "start_1",
        "probe_any",
        "handshake_key_request",
        "configure_device_1",
        "log_read_1",
        "log_delivered_1",
        "disconnect_1",
        "handshake_takeover_request",
    ] {
        assert!(
            decode_s2c(&golden(name)).is_err(),
            "{name} decoded as a server message"
        );
    }

    // Server messages must not decode as client messages.
    for name in [
        "discovery_1",
        "pong_1",
        "ack_stop_1",
        "nack_configure_device_1",
        "log_1",
        "event_1",
        "log_data_1",
        "epoch_started_1",
        "handshake_key_accept",
        "ack_disconnect_1",
        "handshake_reject_in_use",
        "event_connection_ending_2",
    ] {
        assert!(
            decode_c2s(&golden(name)).is_err(),
            "{name} decoded as a client message"
        );
    }

    // The error says why, not just that decoding failed.
    assert!(matches!(
        decode_c2s(&golden("discovery_1")),
        Err(ControlError::WrongDirection(_))
    ));
}

// Checks body-level rules that framing alone cannot catch: wrong length, zero port,
// nonzero key-mode session id, non-boolean, flag mismatch and unknown codes.
#[test]
fn decode_rejects_bad_bodies() {
    // Body longer than the type needs: PING with an extra body byte (re-framed with a longer body).
    let mut long_ping = golden("ping_1");
    long_ping.insert(16, 0);
    long_ping[10] = 5;
    assert!(matches!(
        decode_c2s(&long_ping),
        Err(ControlError::BadBody(_))
    ));

    // Handshake with data_port 0.
    let mut hs = golden("handshake_key_request");
    hs[12 + 48] = 0;
    hs[12 + 49] = 0;
    assert!(matches!(decode_c2s(&hs), Err(ControlError::BadBody(_))));

    // Key-mode handshake with a nonzero session id.
    let mut hs = golden("handshake_key_request");
    hs[12 + 40] = 1;
    assert!(matches!(decode_c2s(&hs), Err(ControlError::BadBody(_))));

    // Discovery `active` outside 0/1.
    let mut disc = golden("discovery_1");
    disc[12 + 24] = 2;
    assert!(matches!(decode_s2c(&disc), Err(ControlError::BadBody(_))));

    // Accepted flag disagrees with the NACK flag.
    let mut resp = golden("handshake_key_accept");
    resp[12] = 0;
    assert!(matches!(decode_s2c(&resp), Err(ControlError::BadBody(_))));

    // Data flags beyond bit 0 in an accepted handshake.
    let mut resp = golden("handshake_session_accept");
    resp[12 + 14] = 0x02;
    assert!(matches!(decode_s2c(&resp), Err(ControlError::BadBody(_))));

    // A configure body with fewer entries than its count.
    let mut configure = golden("configure_1");
    configure[12 + 5] = 4;
    assert!(matches!(
        decode_c2s(&configure),
        Err(ControlError::BadBody(_))
    ));

    // Unknown log level.
    let mut log = golden("log_1");
    log[12 + 5] = 4;
    assert!(matches!(decode_s2c(&log), Err(ControlError::BadBody(_))));

    // Unknown reason code and capture state.
    let mut nack = golden("nack_configure_device_1");
    nack[12 + 5] = 99;
    assert!(matches!(decode_s2c(&nack), Err(ControlError::BadBody(_))));
    let mut pong = golden("pong_1");
    pong[12 + 4] = 9;
    assert!(matches!(decode_s2c(&pong), Err(ControlError::BadBody(_))));
}

/// Builds a DISCOVERY datagram with a raw name field, bypassing the encoder's
/// validation so decoder limits can be tested directly.
fn raw_discovery(name_len_field: u8, name: &[u8]) -> Vec<u8> {
    // Body: device id, nonce, `active`, then the length-prefixed name.
    let mut body = Vec::new();
    body.extend_from_slice(&DEVICE.0);
    body.extend_from_slice(&nonce(0).0);
    body.push(0);
    body.push(name_len_field);
    body.extend_from_slice(name);

    // Header: magic, version 2, DISCOVERY, flags 0, attempt 1, txid 7, body length.
    let mut out = vec![0x43, 0xc5, 2, 0x20, 0, 1, 7, 0, 0, 0];
    out.extend_from_slice(&(body.len() as u16).to_le_bytes());
    out.extend_from_slice(&body);

    out
}

// Checks string limits, truncated and trailing string bytes, and invalid UTF-8.
#[test]
fn decode_rejects_bad_strings() {
    // Valid lengths, including the 32-byte maximum.
    assert!(decode_s2c(&raw_discovery(3, b"abc")).is_ok());
    assert!(decode_s2c(&raw_discovery(32, &[b'a'; 32])).is_ok());

    // One byte over the maximum.
    assert!(matches!(
        decode_s2c(&raw_discovery(33, &[b'a'; 33])),
        Err(ControlError::StringTooLong {
            max: 32,
            actual: 33
        })
    ));

    // Length byte longer than the remaining body.
    assert!(matches!(
        decode_s2c(&raw_discovery(5, b"abc")),
        Err(ControlError::BadBody(_))
    ));

    // Trailing bytes after the string.
    assert!(matches!(
        decode_s2c(&raw_discovery(2, b"abc")),
        Err(ControlError::BadBody(_))
    ));

    // Invalid UTF-8.
    assert_eq!(
        decode_s2c(&raw_discovery(2, &[0xff, 0xfe])),
        Err(ControlError::InvalidUtf8)
    );
}

// Checks that the encoder refuses a mismatched `Auth`, a zero attempt, over-long
// strings and an oversized body, while accepting the exact maximum.
#[test]
fn encode_rejects_mismatched_auth_and_limits() {
    let k = keys();

    let ping = C2S::Session(SessionRequest {
        conn_id: 1,
        kind: RequestKind::Ping,
    });
    let probe = C2S::Probe {
        device_filter: DeviceId([0; 8]),
    };
    let Msg::C2s(hs) = handshake_request(HandshakeMode::Key, 0, 0x10, SessionId([0; 8])) else {
        unreachable!()
    };

    // Client messages each accept exactly one kind of trailer.
    for a in [Auth::None, Auth::Zero, Auth::Handshake(KEY)] {
        assert_eq!(encode_c2s(&ping, 1, 2, a), Err(ControlError::AuthMismatch));
    }
    for a in [Auth::Zero, Auth::Handshake(KEY), Auth::Conn(&k.conn1)] {
        assert_eq!(encode_c2s(&probe, 1, 1, a), Err(ControlError::AuthMismatch));
    }
    for a in [Auth::None, Auth::Zero, Auth::Conn(&k.conn1)] {
        assert_eq!(encode_c2s(&hs, 1, 1, a), Err(ControlError::AuthMismatch));
    }

    // Server messages likewise; an accepted handshake needs a connection key.
    let accepted = S2C::Handshake(HandshakeResponse {
        accepted: true,
        reason: ReasonCode::Ok,
        session_id: SESSION,
        conn_id: 1,
        data_flags: 0,
        reason_text: String::new(),
    });
    let rejected = S2C::Handshake(HandshakeResponse {
        accepted: false,
        reason: ReasonCode::BadProof,
        session_id: SessionId([0; 8]),
        conn_id: 0,
        data_flags: 0,
        reason_text: String::new(),
    });
    let pong = S2C::Pong {
        conn_id: 1,
        capture_state: CaptureState::Running,
        epoch: 1,
    };
    let discovery = S2C::Discovery {
        device_id: DEVICE,
        nonce: nonce(0),
        active: true,
        name: String::new(),
    };

    assert_eq!(
        encode_s2c(&accepted, 1, 1, Auth::Zero),
        Err(ControlError::AuthMismatch)
    );
    assert_eq!(
        encode_s2c(&rejected, 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::AuthMismatch)
    );
    assert_eq!(
        encode_s2c(&pong, 1, 1, Auth::None),
        Err(ControlError::AuthMismatch)
    );
    assert_eq!(
        encode_s2c(&discovery, 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::AuthMismatch)
    );

    // Attempt zero.
    assert_eq!(
        encode_c2s(&ping, 0, 2, Auth::Conn(&k.conn1)),
        Err(ControlError::ZeroAttempt)
    );

    // Over-long strings.
    let long_name = S2C::Discovery {
        device_id: DEVICE,
        nonce: nonce(0),
        active: false,
        name: "a".repeat(33),
    };
    assert!(matches!(
        encode_s2c(&long_name, 1, 1, Auth::None),
        Err(ControlError::StringTooLong { .. })
    ));
    let long_reason = S2C::Nack {
        conn_id: 1,
        request_type: ControlType::StartCapture,
        reason: ReasonCode::Busy,
        detail: 0xFF,
        reason_text: "a".repeat(49),
    };
    assert!(matches!(
        encode_s2c(&long_reason, 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::StringTooLong {
            max: 48,
            actual: 49
        })
    ));
    let C2S::Handshake(mut long_pc) = hs else {
        unreachable!()
    };
    long_pc.pc_name = "é".repeat(17); // 34 bytes
    assert!(matches!(
        encode_c2s(&C2S::Handshake(long_pc), 1, 1, Auth::Handshake(KEY)),
        Err(ControlError::StringTooLong {
            max: 32,
            actual: 34
        })
    ));

    // Oversized body: conn_id 4 + op and count 2 + 42 entries of 6 = 258 bytes;
    // one entry fewer is 252 and fits the 256-byte limit.
    let configure = |entries: usize| {
        C2S::Session(SessionRequest {
            conn_id: 1,
            kind: RequestKind::ConfigureCapture(Configure {
                op: ConfigOp::Get,
                entries: vec![ConfigEntry::numeric(1, TARGET_GLOBAL, 0); entries],
            }),
        })
    };
    assert_eq!(
        encode_c2s(&configure(42), 1, 1, Auth::Conn(&k.conn1)),
        Err(ControlError::BodyTooLong(258))
    );
    assert!(encode_c2s(&configure(41), 1, 1, Auth::Conn(&k.conn1)).is_ok());
}

// Checks device key length bounds and that `Debug` never reveals key bytes.
#[test]
fn key_validation_and_debug_redaction() {
    assert!(validate_device_key(&[0; 15]).is_err());
    assert!(validate_device_key(&[0; 16]).is_ok());
    assert!(validate_device_key(&[0; 63]).is_ok());
    assert!(validate_device_key(&[0; 64]).is_err());
    assert!(validate_device_key(KEY).is_ok());

    // Neither key bytes nor any array syntax may appear in `Debug` output.
    let k = keys();
    for text in [format!("{:?}", k.session), format!("{:?}", k.conn1)] {
        assert!(!text.contains(&hex::encode(k.session.as_bytes())[..8]));
        assert!(!text.contains('['));
    }

    // Round-trip through the storage constructor.
    assert_eq!(
        SessionKey::from_bytes(*k.session.as_bytes()).as_bytes(),
        k.session.as_bytes()
    );
}

// Checks `TryFrom<u8>` for the wire enums accepts defined values and rejects the rest.
#[test]
fn enum_conversions() {
    // Defined values convert and round-trip; the first undefined one is rejected.
    for value in 0..=13u8 {
        assert_eq!(ReasonCode::try_from(value).unwrap() as u8, value);
    }
    assert!(ReasonCode::try_from(14).is_err());

    for value in 1..=5u8 {
        assert_eq!(EndingReason::try_from(value).unwrap() as u8, value);
    }
    assert!(EndingReason::try_from(0).is_err());
    assert!(EndingReason::try_from(6).is_err());

    // An unknown ending reason from a newer C5 reads as IDLE.
    assert_eq!(EndingReason::from_wire(1), EndingReason::TakenOver);
    assert_eq!(EndingReason::from_wire(9), EndingReason::Idle);

    for value in 0..=4u8 {
        assert_eq!(CaptureState::try_from(value).unwrap() as u8, value);
    }
    assert!(CaptureState::try_from(5).is_err());

    for value in [
        0x02u8, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x20, 0x21, 0x22,
        0x23, 0x80, 0x81, 0x82, 0x83, 0x84, 0x85,
    ] {
        assert_eq!(ControlType::try_from(value).unwrap() as u8, value);
    }

    for value in [0x00u8, 0x01, 0x0E, 0x24, 0x86] {
        assert!(ControlType::try_from(value).is_err());
    }

    for value in 0..=8u8 {
        assert_eq!(UpdateState::try_from(value).unwrap() as u8, value);
    }
    assert!(UpdateState::try_from(9).is_err());
    for value in 0..=15u8 {
        assert_eq!(UpdateError::try_from(value).unwrap() as u8, value);
    }
    assert!(UpdateError::try_from(16).is_err());
}

// Checks the encrypted form of the data record vector under connection 2's
// data key, and that decryption restores a record that parses.
#[test]
fn encrypted_record_matches() {
    let json = vectors();
    let expected = &json["encrypted_record"];
    let record_json: serde_json::Value = serde_json::from_str(RECORD_VECTORS).unwrap();
    let fields = &record_json["record"];

    // The plaintext record: the documented header fields and the index pattern.
    let payload: [u8; PAYLOAD_BYTES] = std::array::from_fn(|i| i as u8);
    let plain = encode_record(
        fields["stream_id"].as_u64().unwrap() as u8,
        fields["capture_epoch"].as_u64().unwrap() as u16,
        fields["sequence"].as_u64().unwrap() as u32,
        &payload,
    );

    // Encryption sets flag bit 0 and changes the CRC and the payload only.
    let key = derive_data_key(&keys().conn2);
    let mut record = plain;
    encrypt_record(&mut record, &key);
    assert_eq!(
        hex::encode(&record[..18]),
        expected["header_hex"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(&record[18..50]),
        expected["first_payload_bytes_hex"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(Sha256::digest(record)),
        expected["record_sha256_hex"].as_str().unwrap()
    );

    // An encrypted record does not parse as plaintext.
    assert!(DataRecord::parse(&record).is_err());

    // Decryption restores the plaintext bytes exactly, flags included.
    decrypt_record(&mut record, &key).unwrap();
    assert_eq!(record, plain);
    assert!(DataRecord::parse(&record).is_ok());
}

// Checks that decryption refuses plaintext, unknown flags and wrong lengths,
// and leaves the record untouched when it refuses.
#[test]
fn decrypt_rejects_unexpected_records() {
    let key = derive_data_key(&keys().conn2);
    let plain = encode_record(0, 1, 2, &[7; PAYLOAD_BYTES]);

    // Plaintext on an encrypted connection.
    let mut record = plain;
    assert_eq!(
        decrypt_record(&mut record, &key),
        Err(protocol::DataError::NotEncrypted)
    );
    assert_eq!(record, plain);

    // Flag bits 1 to 15.
    let mut record = plain;
    encrypt_record(&mut record, &key);
    record[6] |= 0x02;
    let before = record;
    assert!(matches!(
        decrypt_record(&mut record, &key),
        Err(protocol::DataError::ReservedFlags(0x0003))
    ));
    assert_eq!(record, before);

    // Wrong length.
    let mut short = vec![0u8; RECORD_BYTES - 1];
    assert_eq!(
        decrypt_record(&mut short, &key),
        Err(protocol::DataError::BadLength(RECORD_BYTES - 1))
    );
}

// Checks that every typed result body round-trips through encode and decode,
// and that decode refuses trailing bytes.
#[test]
fn result_bodies_round_trip() {
    let status = StatusResult {
        capture_state: CaptureState::Running,
        capture_epoch: 7,
        data_flags: 1,
        forwarded: 1,
        dropped: 2,
        send_retries: 3,
        ready_low: 4,
        uart_errors: 5,
        ag32_records_sent: 6,
        ag32_spi_errors: 7,
        ag32_source_overruns: 8,
        ag32_queue_overruns: 9,
        ag32_crc_errors: 10,
        ag32_dma_errors: 11,
        ag32_control_errors: 12,
        cameras: [3, 3, 7],
        rssi_dbm: -61,
        channel: 36,
        phy: 4,
        min_free_heap: 123_456,
    };
    let bytes = status.encode();
    assert_eq!(bytes.len(), 62);
    assert_eq!(StatusResult::decode(&bytes).unwrap(), status);

    let info = DeviceInfo {
        device_id: DEVICE,
        uptime_s: 99,
        reset_reason: 3,
        last_fault: 0,
        fault_count: 2,
        uart_version: 2,
        ag32_boot_id: 0x1234_5678,
        bitstream_sha256_prefix: [1, 2, 3, 4, 5, 6, 7, 8],
        c5_identity: "1.2.0+g1a2b3c4.3fa81c02".into(),
        ag32_identity: "0.1.0+gffbadfb.0d01b13f".into(),
        name: "LunaTrack-0708".into(),
        image_flags: protocol::IMAGE_TRIAL,
        boot_number: 42,
        log_flags: protocol::LOG_RECORDING_STORED,
    };
    assert_eq!(DeviceInfo::decode(&info.encode().unwrap()).unwrap(), info);

    let sessions = SessionPage {
        total: 3,
        entries: vec![
            SessionEntry {
                session_id: SESSION,
                idle_s: 5,
                current: true,
                pc_name: "lab-pc".to_owned(),
            },
            SessionEntry {
                session_id: SESSION,
                idle_s: 6,
                current: false,
                pc_name: String::new(),
            },
        ],
    };
    assert_eq!(
        SessionPage::decode(&sessions.encode().unwrap()).unwrap(),
        sessions
    );

    // Eight full names take two pages, and each page fits an `ACK` result.
    let full = SessionEntry {
        session_id: SESSION,
        idle_s: 5,
        current: false,
        pc_name: "n".repeat(protocol::MAX_NAME_BYTES),
    };
    let all = vec![full; 8];
    let page = SessionPage::of(&all, 0).unwrap();

    assert_eq!((page.total, page.entries.len()), (8, 5));
    assert!(page.encode().unwrap().len() <= protocol::MAX_BODY_BYTES - 5);

    let rest = SessionPage::of(&all, 5).unwrap();

    assert_eq!((rest.total, rest.entries.len()), (8, 3));
    assert_eq!(SessionPage::of(&all, 8).unwrap().entries.len(), 0);

    let ticket = UpdateTicket {
        port: 47_532,
        token: [9; 16],
    };
    assert_eq!(UpdateTicket::decode(&ticket.encode()).unwrap(), ticket);

    let update = UpdateStatus {
        state: UpdateState::RolledBack,
        received: 10,
        image_bytes: 10,
        error: UpdateError::CameraRegression,
        detail: 1,
        target: "1.2.0.3fa81c02".into(),
    };
    let mut bytes = update.encode().unwrap();
    assert_eq!(UpdateStatus::decode(&bytes).unwrap(), update);

    // A trailing byte is a layout error, not something to ignore.
    bytes.push(0);
    assert!(matches!(
        UpdateStatus::decode(&bytes),
        Err(ControlError::BadBody(_))
    ));
}

// Checks that the request tails without vectors round-trip through the codec.
#[test]
fn request_tails_round_trip() {
    let k = keys();
    let kinds = [
        RequestKind::DeviceInfo,
        RequestKind::UpdateStatus,
        RequestKind::DeviceAction(DeviceAction::Reboot),
        RequestKind::DeviceAction(DeviceAction::FactoryReset {
            confirm: protocol::CONFIRM_VALUE,
        }),
        RequestKind::DeviceAction(DeviceAction::RevokeSession(SESSION)),
        RequestKind::DeviceAction(DeviceAction::Other {
            action: 42,
            args: vec![1, 2],
        }),
        RequestKind::UpdateBegin(UpdateBegin {
            image_bytes: 1_234_567,
            sha256: [0xAB; 32],
            version: "1.2.0".into(),
        }),
        RequestKind::ConfigureDevice(Configure {
            op: ConfigOp::Set,
            entries: vec![ConfigEntry::text(device_param::DEVICE_NAME, "lab")],
        }),
    ];

    for kind in kinds {
        let message = C2S::Session(SessionRequest {
            conn_id: CONN_ID_1,
            kind,
        });
        let bytes = encode_c2s(&message, 1, 9, Auth::Conn(&k.conn1)).unwrap();
        assert_eq!(decode_c2s(&bytes).unwrap().message, message);
    }

    // Every update progress event carries a whole UPDATE_STATUS result.
    let event = S2C::Event {
        conn_id: CONN_ID_1,
        event: Event::UpdateProgress(UpdateStatus {
            state: UpdateState::Receiving,
            received: 1,
            image_bytes: 2,
            error: UpdateError::None,
            detail: 0xFF,
            target: String::new(),
        }),
    };
    let bytes = encode_s2c(&event, 1, 3, Auth::Conn(&k.conn1)).unwrap();
    assert_eq!(decode_s2c(&bytes).unwrap().message, event);

    // CAMERA_RECONNECT is event 10 with a camera and a state byte.
    let event = Event::CameraReconnect {
        camera: 2,
        state: 1,
    };
    assert_eq!((event.code(), event.name()), (10, "CAMERA_RECONNECT"));
    let event = S2C::Event {
        conn_id: CONN_ID_1,
        event,
    };
    let bytes = encode_s2c(&event, 1, 4, Auth::Conn(&k.conn1)).unwrap();
    assert!(bytes.windows(3).any(|w| w == [10, 2, 1]));
    assert_eq!(decode_s2c(&bytes).unwrap().message, event);
}
