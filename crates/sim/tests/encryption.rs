//! Data encryption: negotiation per policy, encrypted records, policy changes.

mod common;

use std::time::Duration;

use common::*;
use protocol::{
    CONFIRM_VALUE, ConfigEntry, ConfigOp, ControlType, DATA_FLAG_ENCRYPTED, DataError, DataKey,
    DataRecord, Event, ReasonCode, RequestKind, S2C, StatusResult, TARGET_GLOBAL, decrypt_record,
    device_param,
};
use sim::DEFAULT_TEST_KEY;

/// `data_flags` the simulator reports in `STATUS`.
fn status_flags(pc: &mut Pc) -> u8 {
    let result = ack_result(pc.call(RequestKind::Status), ControlType::Status);

    StatusResult::decode(&result)
        .expect("a status result")
        .data_flags
}

#[test]
fn policy_decides_data_flags_from_the_request_flag() {
    // Property: policy 0 is always plaintext, 1 follows the PC's ENCRYPT_DATA
    // flag, 2 is always encrypted; HANDSHAKE and STATUS agree.
    let cases = [
        (0, false, 0),
        (0, true, 0),
        (1, false, 0),
        (1, true, DATA_FLAG_ENCRYPTED),
        (2, false, DATA_FLAG_ENCRYPTED),
        (2, true, DATA_FLAG_ENCRYPTED),
    ];

    for (policy, ask, expected) in cases {
        let rig = Rig::start(|c| c.data_encryption = policy);
        let mut pc = Pc::new(rig.addr);
        pc.ask_encryption = ask;

        let reply = pc.pair(DEFAULT_TEST_KEY, &rig.fresh_discovery());

        assert!(reply.response.accepted);
        assert_eq!(
            reply.response.data_flags, expected,
            "policy {policy}, asked {ask}"
        );
        assert_eq!(status_flags(&mut pc), expected);
    }
}

#[test]
fn encrypted_records_decrypt_and_parse() {
    // Property: with encryption negotiated every record is marked encrypted,
    // fails as plaintext, and decrypts with the derived data key into a valid
    // record; the wrong key leaves a bad CRC; frames still decode exactly.
    let (rig, mut pc) = connected_asking(|_| {}, true);
    let epoch = match pc.call(RequestKind::Start) {
        S2C::EpochStarted { epoch, .. } => epoch,
        other => panic!("expected EPOCH_STARTED, got {other:?}"),
    };

    let (bytes, _) = recv_datagram(&pc.data, WAIT).expect("a data record");
    assert!(matches!(
        DataRecord::parse(&bytes),
        Err(DataError::ReservedFlags(1))
    ));

    let mut wrong = bytes.clone();
    decrypt_record(&mut wrong, &DataKey::from_bytes([0; 16])).expect("flag bit is set");
    assert!(matches!(
        DataRecord::parse(&wrong),
        Err(DataError::BadCrc { .. })
    ));

    let mut right = bytes;
    decrypt_record(&mut right, &pc.data_key()).expect("flag bit is set");
    let record = DataRecord::parse(&right).expect("a valid record");
    assert!(record.stream_id < 3);
    assert_eq!(record.epoch, epoch);

    // The whole pipeline sees exact frames when it decrypts first. The record
    // taken above is missing, so the first frame of one stream may be lost;
    // classify matches frames against the expected sequence instead.
    let mut rx = DataRx::new();
    rx.key = Some(pc.data_key());
    rx.start_epoch(epoch);
    rx.pump(&pc.data, Duration::from_secs(10), |rx| rx.have_frames(3));

    assert!(rx.have_frames(3));
    assert_eq!(rx.bad_datagrams, 0);
    for stream in 0..3u8 {
        let (matched, wrong) = classify(stream, &rx.frames[usize::from(stream)], 8);
        assert_eq!(wrong, 0, "stream {stream}");
        assert!(matched >= 3, "stream {stream}");
    }
    assert!(rig.sim.stats().records_encrypted > 0);
}

#[test]
fn plaintext_connection_sends_plain_records() {
    // Property: without negotiation the records parse as they are.
    let (rig, mut pc) = connected(|_| {});
    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));

    let (bytes, _) = recv_datagram(&pc.data, WAIT).expect("a data record");

    assert!(DataRecord::parse(&bytes).is_ok());
    assert_eq!(rig.sim.stats().records_encrypted, 0);
}

#[test]
fn lowered_policy_needs_confirm_and_affects_only_later_connections() {
    // Property: lowering needs the CONFIRM entry, sends ENCRYPTION_POLICY,
    // leaves the current connection encrypted, and the next connection is
    // plaintext.
    let (rig, mut pc) = connected(|c| c.data_encryption = 2);
    assert_eq!(status_flags(&mut pc), DATA_FLAG_ENCRYPTED);

    let lower = ConfigEntry::numeric(device_param::DATA_ENCRYPTION, TARGET_GLOBAL, 1);
    let confirm = ConfigEntry::numeric(device_param::CONFIRM, TARGET_GLOBAL, CONFIRM_VALUE as i32);

    // Without CONFIRM, and with a wrong value: DENIED naming the entry.
    let denied = pc.configure_device(ConfigOp::Set, vec![lower.clone()]);
    assert_eq!(nack_of(denied), (ReasonCode::Denied, 0));
    let wrong = ConfigEntry::numeric(device_param::CONFIRM, TARGET_GLOBAL, 1);
    let denied = pc.configure_device(ConfigOp::Set, vec![wrong, lower.clone()]);
    assert_eq!(nack_of(denied), (ReasonCode::Denied, 1));

    // With CONFIRM the change is accepted and CONFIRM is not echoed.
    let reply = pc.configure_device(ConfigOp::Set, vec![lower, confirm]);
    let result = configure_result(reply, ControlType::ConfigureDevice);
    assert_eq!(result.entries.len(), 1);
    assert_eq!(
        value_of(&result, device_param::DATA_ENCRYPTION, TARGET_GLOBAL),
        1
    );

    let (header, message) = pc.next_unsolicited(WAIT).expect("an EVENT");
    assert_eq!(header.txid, 1);
    assert!(matches!(
        message,
        S2C::Event {
            event: Event::EncryptionPolicy {
                previous: 2,
                new: 1
            },
            ..
        }
    ));

    // The connection that asked for the change keeps its flags.
    assert_eq!(status_flags(&mut pc), DATA_FLAG_ENCRYPTED);

    // A later connection follows the new policy.
    let mut second = take_over(&rig);
    assert_eq!(status_flags(&mut second), 0);
}
