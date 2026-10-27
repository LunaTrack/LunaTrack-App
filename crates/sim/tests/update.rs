//! Firmware update: ticket, TCP upload, verification, reboot and self-test.

mod common;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

use common::*;
use protocol::{
    CaptureState, ConfigOp, ControlType, DeviceAction, DeviceInfo, Event, IMAGE_TRIAL, ReasonCode,
    RequestKind, S2C, UpdateBegin, UpdateError, UpdateState, UpdateStatus, UpdateTicket,
};
use sha2::{Digest, Sha256};
use sim::{DEFAULT_FIRMWARE, UpdateOutcome};

const BEGIN: ControlType = ControlType::UpdateBegin;

/// Version string of the images these tests upload.
const VERSION: &str = "9.9.9+gtest.cafe0001";

/// A deterministic image of `len` bytes.
fn image(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 31 + 7) as u8).collect()
}

/// `UPDATE_BEGIN` body for `data`, announcing `claimed_len` bytes.
fn begin_body(data: &[u8], claimed_len: u32) -> UpdateBegin {
    UpdateBegin {
        image_bytes: claimed_len,
        sha256: Sha256::digest(data).into(),
        version: VERSION.to_owned(),
    }
}

/// Sends `UPDATE_BEGIN` and returns the ticket.
fn begin(pc: &mut Pc, data: &[u8]) -> UpdateTicket {
    let body = begin_body(data, data.len() as u32);
    let result = ack_result(pc.call(RequestKind::UpdateBegin(body)), BEGIN);

    UpdateTicket::decode(&result).expect("a ticket")
}

/// Connects to the update socket, sends `token` and `payload`, and waits for
/// the simulator to close. Write errors are ignored: a refused upload closes
/// the socket while the PC is still sending.
fn upload(pc: &Pc, ticket: &UpdateTicket, token: [u8; 16], payload: &[u8]) {
    let mut stream = TcpStream::connect((pc.sim.ip(), ticket.port)).expect("connect");

    let _ = stream.write_all(&token);
    let _ = stream.write_all(payload);
    // Half-close so that a short upload shows up as a closed connection.
    let _ = stream.shutdown(Shutdown::Write);

    stream.set_read_timeout(Some(WAIT)).expect("set timeout");
    let _ = stream.read_to_end(&mut Vec::new());
}

/// The current `UPDATE_STATUS`.
fn status(pc: &mut Pc) -> UpdateStatus {
    let result = ack_result(
        pc.call(RequestKind::UpdateStatus),
        ControlType::UpdateStatus,
    );

    UpdateStatus::decode(&result).expect("an update status")
}

/// Polls `UPDATE_STATUS` until `state` shows up.
fn wait_for(pc: &mut Pc, state: UpdateState) -> UpdateStatus {
    let deadline = Instant::now() + Duration::from_secs(5);

    loop {
        let current = status(pc);
        if current.state == state {
            return current;
        }
        assert!(
            Instant::now() < deadline,
            "waiting for {state:?}, still {current:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Announces, uploads and waits for `READY`.
fn push_image(pc: &mut Pc, data: &[u8]) -> UpdateStatus {
    let ticket = begin(pc, data);
    upload(pc, &ticket, ticket.token, data);

    wait_for(pc, UpdateState::Ready)
}

/// The `DEVICE_INFO` of the connection.
fn info(pc: &mut Pc) -> DeviceInfo {
    let result = ack_result(pc.call(RequestKind::DeviceInfo), ControlType::DeviceInfo);

    DeviceInfo::decode(&result).expect("a device info result")
}

/// `REBOOT`, then a new connection.
fn reboot(rig: &Rig, pc: &mut Pc) -> Pc {
    ack_result(
        pc.call(RequestKind::DeviceAction(DeviceAction::Reboot)),
        ControlType::DeviceAction,
    );

    reconnect(rig)
}

#[test]
fn full_update_ends_confirmed_with_the_new_identity() {
    // Property: BEGIN, upload, READY, REBOOT, reconnect shows SELF_TEST with
    // the trial flag and blocked capture, then CONFIRMED and the new identity;
    // the starting connection got UPDATE_PROGRESS events ending in READY.
    let (rig, mut pc) = connected(|c| c.self_test_ms = 800);
    let data = image(100_000);

    let ticket = begin(&mut pc, &data);
    assert_eq!(status(&mut pc).state, UpdateState::WaitingForTcp);
    upload(&pc, &ticket, ticket.token, &data);

    // Progress events arrive without polling; the last one is READY.
    std::thread::sleep(Duration::from_millis(200));
    let events: Vec<_> = pc
        .collect_unsolicited(Duration::from_millis(300))
        .into_iter()
        .filter_map(|(_, message)| match message {
            S2C::Event {
                event: Event::UpdateProgress(status),
                ..
            } => Some(status),
            _ => None,
        })
        .collect();
    assert_eq!(events.last().map(|s| s.state), Some(UpdateState::Ready));

    let ready = wait_for(&mut pc, UpdateState::Ready);
    assert_eq!(ready.received, 100_000);
    assert_eq!(ready.image_bytes, 100_000);
    assert_eq!(ready.error, UpdateError::None);
    assert_eq!(ready.target, VERSION);

    // The old image keeps running until the reboot.
    assert_eq!(info(&mut pc).c5_identity, DEFAULT_FIRMWARE);

    let mut pc = reboot(&rig, &mut pc);
    let trial = info(&mut pc);
    assert_eq!(trial.image_flags & IMAGE_TRIAL, IMAGE_TRIAL);
    assert_eq!(trial.c5_identity, DEFAULT_FIRMWARE);
    assert_eq!(status(&mut pc).state, UpdateState::SelfTest);

    // Capture changes wait for the verdict; STOP is still fine.
    assert_eq!(
        nack_of(pc.call(RequestKind::Start)),
        (ReasonCode::UpdateActive, 0xFF)
    );
    let configure = pc.configure_capture(ConfigOp::Get, Vec::new());
    assert_eq!(nack_of(configure), (ReasonCode::UpdateActive, 0xFF));
    assert_eq!(
        nack_of(pc.call(RequestKind::DeviceAction(DeviceAction::RebootAg32))),
        (ReasonCode::UpdateActive, 0xFF)
    );

    let done = wait_for(&mut pc, UpdateState::Confirmed);
    assert_eq!(done.target, VERSION);
    let after = info(&mut pc);
    assert_eq!(after.c5_identity, VERSION);
    assert_eq!(after.image_flags & IMAGE_TRIAL, 0);

    // Capture works again.
    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
}

#[test]
fn wrong_sha256_fails_the_update() {
    // Property: an image that does not hash to the announced SHA-256 ends in
    // FAILED with SHA256_MISMATCH and never becomes READY.
    let (_rig, mut pc) = connected(|_| {});
    let data = image(20_000);
    let mut other = data.clone();
    other[10] ^= 0x01;

    let body = begin_body(&other, data.len() as u32);
    let result = ack_result(pc.call(RequestKind::UpdateBegin(body)), BEGIN);
    let ticket = UpdateTicket::decode(&result).expect("a ticket");
    upload(&pc, &ticket, ticket.token, &data);

    let failed = wait_for(&mut pc, UpdateState::Failed);
    assert_eq!(failed.error, UpdateError::Sha256Mismatch);
    assert_eq!(failed.received, 20_000);
}

#[test]
fn bad_token_and_bad_length_fail_the_transfer() {
    // Property: a wrong token is WRONG_TOKEN, a short upload and a long one
    // are WRONG_LENGTH; a new UPDATE_BEGIN is possible after each failure.
    let (_rig, mut pc) = connected(|_| {});
    let data = image(30_000);

    let ticket = begin(&mut pc, &data);
    upload(&pc, &ticket, [0xEE; 16], &data);
    assert_eq!(
        wait_for(&mut pc, UpdateState::Failed).error,
        UpdateError::WrongToken
    );

    let ticket = begin(&mut pc, &data);
    upload(&pc, &ticket, ticket.token, &data[..data.len() - 100]);
    assert_eq!(
        wait_for(&mut pc, UpdateState::Failed).error,
        UpdateError::WrongLength
    );

    let ticket = begin(&mut pc, &data);
    let mut long = data.clone();
    long.extend_from_slice(&[0; 64]);
    upload(&pc, &ticket, ticket.token, &long);
    assert_eq!(
        wait_for(&mut pc, UpdateState::Failed).error,
        UpdateError::WrongLength
    );
}

#[test]
fn update_begin_is_checked_and_can_be_cancelled() {
    // Property: running capture is INVALID_STATE, an oversize image
    // INVALID_PARAM, a second BEGIN during a transfer UPDATE_ACTIVE, and zero
    // bytes cancel the transfer.
    let (_rig, mut pc) = connected(|_| {});
    let data = image(1000);

    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    let running = pc.call(RequestKind::UpdateBegin(begin_body(&data, 1000)));
    assert_eq!(nack_of(running), (ReasonCode::InvalidState, 0xFF));
    assert!(matches!(pc.call(RequestKind::Stop), S2C::Ack { .. }));

    let big = pc.call(RequestKind::UpdateBegin(begin_body(&data, 1_900_001)));
    assert_eq!(nack_of(big), (ReasonCode::InvalidParam, 0xFF));

    begin(&mut pc, &data);
    let again = pc.call(RequestKind::UpdateBegin(begin_body(&data, 1000)));
    assert_eq!(nack_of(again), (ReasonCode::UpdateActive, 0xFF));

    ack_result(
        pc.call(RequestKind::UpdateBegin(begin_body(&data, 0))),
        BEGIN,
    );
    let cancelled = status(&mut pc);
    assert_eq!(cancelled.state, UpdateState::Failed);
    assert_eq!(cancelled.error, UpdateError::Cancelled);

    // The capture state was never touched by the refused requests.
    match pc.call(RequestKind::Ping) {
        S2C::Pong { capture_state, .. } => assert_eq!(capture_state, CaptureState::Stopped),
        other => panic!("expected PONG, got {other:?}"),
    }
}

#[test]
fn failing_self_test_rolls_back_and_keeps_the_identity() {
    // Property: with the rollback outcome the update ends ROLLED_BACK with
    // CAPTURE_REGRESSION and detail 0, and the old identity stays.
    let (rig, mut pc) = connected(|c| {
        c.self_test_ms = 100;
        c.update_outcome = UpdateOutcome::Rollback;
    });
    push_image(&mut pc, &image(5000));

    let mut pc = reboot(&rig, &mut pc);
    let done = wait_for(&mut pc, UpdateState::RolledBack);

    assert_eq!(done.error, UpdateError::CaptureRegression);
    assert_eq!(done.detail, 0);
    assert_eq!(info(&mut pc).c5_identity, DEFAULT_FIRMWARE);
}

#[test]
fn reboot_during_self_test_rolls_back() {
    // Property: a REBOOT while the self-test runs rolls the update back with
    // RESET_DURING_SELF_TEST.
    let (rig, mut pc) = connected(|c| c.self_test_ms = 10_000);
    push_image(&mut pc, &image(5000));

    let mut pc = reboot(&rig, &mut pc);
    assert_eq!(status(&mut pc).state, UpdateState::SelfTest);

    let mut pc = reboot(&rig, &mut pc);
    let done = status(&mut pc);

    assert_eq!(done.state, UpdateState::RolledBack);
    assert_eq!(done.error, UpdateError::ResetDuringSelfTest);
    assert_eq!(info(&mut pc).c5_identity, DEFAULT_FIRMWARE);
}
