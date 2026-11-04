//! `DEVICE_INFO` and `DEVICE_ACTION`.

mod common;

use std::time::Duration;

use common::*;
use protocol::{
    CONFIRM_VALUE, CaptureState, ConfigEntry, ConfigOp, ControlType, DeviceAction, DeviceInfo,
    Event, IMAGE_ROLLED_BACK, IMAGE_TRIAL, LogSource, ReasonCode, RequestKind, S2C, SessionEntry,
    SessionId, SessionPage, TARGET_GLOBAL, capture_param as cp, device_param as dp,
};
use sim::{DEFAULT_DEVICE_ID, DEFAULT_FIRMWARE};

const ACTION: ControlType = ControlType::DeviceAction;

/// Runs a device action and returns the reply.
fn act(pc: &mut Pc, action: DeviceAction) -> S2C {
    pc.call(RequestKind::DeviceAction(action))
}

/// The `DEVICE_INFO` of the connection.
fn info(pc: &mut Pc) -> DeviceInfo {
    let result = ack_result(pc.call(RequestKind::DeviceInfo), ControlType::DeviceInfo);

    DeviceInfo::decode(&result).expect("a device info result")
}

/// The sessions listed by `LIST_SESSIONS`, every page together.
fn sessions(pc: &mut Pc) -> Vec<SessionEntry> {
    let mut entries = Vec::new();

    loop {
        let first = u8::try_from(entries.len()).expect("a page start");
        let action = DeviceAction::ListSessions { first };
        let page =
            SessionPage::decode(&ack_result(act(pc, action), ACTION)).expect("a session page");

        assert!(!page.entries.is_empty() || entries.is_empty());
        entries.extend(page.entries);

        if entries.len() >= usize::from(page.total) {
            return entries;
        }
    }
}

#[test]
fn device_info_reports_the_simulator_identity() {
    // Property: DEVICE_INFO decodes and carries the id, name, identities,
    // fixed AG32 fields and no image flags.
    let (_rig, mut pc) = connected(|_| {});

    let info = info(&mut pc);

    assert_eq!(info.device_id, DEFAULT_DEVICE_ID);
    assert_eq!(info.name, "lunatrack-sim");
    assert_eq!(info.c5_identity, DEFAULT_FIRMWARE);
    assert_eq!(info.ag32_identity, "sim-ag32.00000000");
    assert_eq!(info.reset_reason, 1);
    assert_eq!((info.last_fault, info.fault_count), (0, 0));
    assert_eq!(info.uart_version, 2);
    assert_eq!(info.bitstream_sha256_prefix, [0x5A; 8]);
    assert_eq!(info.image_flags & (IMAGE_TRIAL | IMAGE_ROLLED_BACK), 0);
    assert!(info.uptime_s < 60);
}

#[test]
fn list_and_revoke_sessions() {
    // Property: LIST_SESSIONS shows every stored session with the current one
    // marked; REVOKE_SESSION removes one, refuses the current one, ignores an
    // unknown one, and a zero id removes all but the current session.
    let (rig, first) = connected(|_| {});
    let a = first.session.as_ref().expect("paired").0;
    let second = take_over(&rig);
    let b = second.session.as_ref().expect("paired").0;
    let mut third = take_over(&rig);
    let c = third.session.as_ref().expect("paired").0;

    // Three sessions, the newest is current; nobody has been idle long.
    let list = sessions(&mut third);
    assert_eq!(list.len(), 3);
    for entry in &list {
        assert_eq!(entry.current, entry.session_id == c);
        assert!(entry.idle_s <= 5);
    }

    // The current session cannot be revoked.
    let refused = act(&mut third, DeviceAction::RevokeSession(c));
    assert_eq!(nack_of(refused), (ReasonCode::InvalidParam, 0xFF));

    // An unknown id is fine and changes nothing.
    ack_result(
        act(
            &mut third,
            DeviceAction::RevokeSession(SessionId([0x77; 8])),
        ),
        ACTION,
    );
    assert_eq!(sessions(&mut third).len(), 3);

    // One session goes.
    ack_result(act(&mut third, DeviceAction::RevokeSession(a)), ACTION);
    let ids: Vec<_> = sessions(&mut third).iter().map(|e| e.session_id).collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&b) && ids.contains(&c) && !ids.contains(&a));

    // Zero keeps only the current one.
    ack_result(
        act(
            &mut third,
            DeviceAction::RevokeSession(SessionId::default()),
        ),
        ACTION,
    );
    let list = sessions(&mut third);
    assert_eq!(list.len(), 1);
    assert!(list[0].current && list[0].session_id == c);
}

#[test]
fn a_session_lists_the_name_of_its_last_handshake() {
    // Property: LIST_SESSIONS gives the name each session last connected with,
    // empty when that handshake gave none, and eight full names reach the PC
    // whole across the pages.
    let rig = Rig::start(|_| {});
    let full = "n".repeat(protocol::MAX_NAME_BYTES);
    let mut pc = Pc::new(rig.addr);

    pc.name = full.clone();
    let discovery = rig.fresh_discovery();
    assert!(pc.pair(sim::DEFAULT_TEST_KEY, &discovery).response.accepted);

    let list = sessions(&mut pc);
    assert_eq!((list.len(), list[0].pc_name.as_str()), (1, full.as_str()));

    // The next handshake of that session gives no name.
    let mut last = Pc::new(rig.addr);
    last.takeover = true;
    last.name.clear();
    let (session_id, session_key) = pc.session.clone().expect("paired");
    let discovery = last.probe();
    let resumed = last.handshake(
        Mode::Session(&session_key),
        discovery.device_id,
        discovery.nonce,
        session_id,
    );
    assert!(resumed.response.accepted);
    assert_eq!(sessions(&mut last)[0].pc_name, "");

    // Eight full names: the store holds them all, past one page.
    for _ in 0..8 {
        let mut next = Pc::new(rig.addr);
        next.takeover = true;
        next.name = full.clone();
        let discovery = next.probe();
        assert!(
            next.pair(sim::DEFAULT_TEST_KEY, &discovery)
                .response
                .accepted
        );
        last = next;
    }

    let list = sessions(&mut last);
    assert_eq!(list.len(), 8);
    assert!(list.iter().all(|entry| entry.pc_name == full));
    assert_eq!(list.iter().filter(|entry| entry.current).count(), 1);
}

#[test]
fn reboot_ag32_stops_capture_and_announces_the_new_boot() {
    // Property: REBOOT_AG32 stops running capture, changes the boot id, ACKs,
    // then sends an AG32 LOG line and EVENT AG32_REBOOTED with that boot id.
    let (_rig, mut pc) = connected(|_| {});
    let before = info(&mut pc).ag32_boot_id;

    configure_result(
        pc.configure_device(
            ConfigOp::Set,
            vec![
                ConfigEntry::numeric(dp::LOG_FORWARD, TARGET_GLOBAL, 3),
                ConfigEntry::numeric(dp::LOG_LEVEL_AG32, TARGET_GLOBAL, 3),
            ],
        ),
        ControlType::ConfigureDevice,
    );
    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    // Flush the lines that the setup itself produced.
    pc.collect_unsolicited(Duration::from_millis(200));

    ack_result(act(&mut pc, DeviceAction::RebootAg32), ACTION);

    let lines = pc.collect_unsolicited(Duration::from_millis(400));
    let boot_id = lines
        .iter()
        .find_map(|(_, message)| match message {
            S2C::Event {
                event:
                    Event::Ag32Rebooted {
                        boot_id,
                        reset_cause,
                    },
                ..
            } => {
                assert_eq!(*reset_cause, 1);
                Some(*boot_id)
            }
            _ => None,
        })
        .expect("an AG32_REBOOTED event");
    assert!(lines.iter().any(|(_, message)| matches!(
        message,
        S2C::Log(line) if line.source == LogSource::Ag32 && line.text == b"sim AG32 booted"
    )));

    let after = info(&mut pc).ag32_boot_id;
    assert_ne!(after, before);
    assert_eq!(after, boot_id);
    match pc.call(RequestKind::Ping) {
        S2C::Pong {
            capture_state,
            epoch,
            ..
        } => {
            assert_eq!(capture_state, CaptureState::Stopped);
            assert_eq!(epoch, 1);
        }
        other => panic!("expected PONG, got {other:?}"),
    }
}

#[test]
fn reboot_ends_the_connection_and_restores_saved_settings() {
    // Property: REBOOT ACKs, then the connection is gone and discovery resumes;
    // volatile settings are lost while saved ones survive.
    let (rig, mut pc) = connected(|_| {});
    let gain = |value| ConfigEntry::numeric(cp::GAIN, 0, value);

    configure_result(
        pc.configure_capture(ConfigOp::Set, vec![gain(40)]),
        ControlType::ConfigureCapture,
    );
    configure_result(
        pc.configure_capture(ConfigOp::Save, Vec::new()),
        ControlType::ConfigureCapture,
    );
    configure_result(
        pc.configure_capture(ConfigOp::Set, vec![gain(50)]),
        ControlType::ConfigureCapture,
    );

    ack_result(act(&mut pc, DeviceAction::Reboot), ACTION);
    // The notice follows the ACK. Until the restart the connection stands, so
    // a ping is still answered; after it the old PC hears nothing more.
    assert_eq!(next_ending(&pc, WAIT), Some((2, String::new())));
    assert!(matches!(pc.call(RequestKind::Ping), S2C::Pong { .. }));
    std::thread::sleep(RESTART_WAIT);
    pc.send_request(RequestKind::Ping);
    pc.expect_silence();

    let mut again = reconnect(&rig);
    let got = configure_result(
        again.configure_capture(ConfigOp::Get, vec![gain(0)]),
        ControlType::ConfigureCapture,
    );
    assert_eq!(numeric_values(&got), vec![40]);
    assert_eq!(rig.sim.stats().connections_ended, 1);
}

#[test]
fn enter_setup_goes_silent_and_then_returns() {
    // Property: after ENTER_SETUP the simulator ignores PROBE and broadcasts
    // nothing for the setup silence, then answers and broadcasts again.
    let (rig, mut pc) = connected(|c| c.setup_silence_ms = 800);

    ack_result(act(&mut pc, DeviceAction::EnterSetup), ACTION);
    std::thread::sleep(RESTART_WAIT);
    drain(&rig.disc);

    let probing = Pc::new(rig.addr);
    let probe = protocol::encode_c2s(
        &protocol::C2S::Probe {
            device_filter: protocol::DeviceId::default(),
        },
        1,
        1,
        protocol::Auth::None,
    )
    .expect("encode probe");
    probing.sock.send_to(&probe, rig.addr).expect("send");
    assert!(recv_discovery(&probing.sock, QUIET).is_none());
    assert!(recv_discovery(&rig.disc, QUIET).is_none());

    // Once the silence is over the usual broadcasts come back.
    assert!(!rig.fresh_discovery().active);
    assert!(!probing.probe().active);
}

#[test]
fn factory_reset_needs_confirm_and_wipes_sessions_and_settings() {
    // Property: a wrong confirm is DENIED; the right one ACKs, forgets the
    // sessions, returns every setting (also DATA_ENCRYPTION) to its default
    // and goes silent like ENTER_SETUP.
    let (rig, mut pc) = connected(|c| {
        c.data_encryption = 2;
        c.setup_silence_ms = 300;
    });
    let (session_id, session_key) = pc.session.clone().expect("paired");
    assert_eq!(sessions(&mut pc).len(), 1);

    let wrong = act(&mut pc, DeviceAction::FactoryReset { confirm: 1 });
    assert_eq!(nack_of(wrong), (ReasonCode::Denied, 0xFF));

    ack_result(
        act(
            &mut pc,
            DeviceAction::FactoryReset {
                confirm: CONFIRM_VALUE,
            },
        ),
        ACTION,
    );
    assert_eq!(next_ending(&pc, WAIT), Some((2, String::new())));
    std::thread::sleep(RESTART_WAIT);
    pc.send_request(RequestKind::Ping);
    pc.expect_silence();

    // The old session is unknown now.
    let discovery = rig.fresh_discovery();
    let mut old = Pc::new(rig.addr);
    let reply = old.handshake(
        Mode::Session(&session_key),
        discovery.device_id,
        discovery.nonce,
        session_id,
    );
    assert_eq!(reply.response.reason, ReasonCode::UnknownSession);

    // The policy is back at its default 1, so a PC that does not ask gets plaintext.
    let mut fresh = reconnect(&rig);
    let policy = configure_result(
        fresh.configure_device(
            ConfigOp::Get,
            vec![ConfigEntry::numeric(dp::DATA_ENCRYPTION, TARGET_GLOBAL, 0)],
        ),
        ControlType::ConfigureDevice,
    );
    assert_eq!(numeric_values(&policy), vec![1]);
    assert_eq!(sessions(&mut fresh).len(), 1);
}

#[test]
fn discovery_can_be_disabled_but_probe_still_answers() {
    // Property: DISCOVERY_ENABLE 0 (saved, then applied by a reboot) stops
    // the broadcasts while PROBE is still answered.
    let (rig, mut pc) = connected(|_| {});

    configure_result(
        pc.configure_device(
            ConfigOp::Set,
            vec![ConfigEntry::numeric(dp::DISCOVERY_ENABLE, TARGET_GLOBAL, 0)],
        ),
        ControlType::ConfigureDevice,
    );
    configure_result(
        pc.configure_device(ConfigOp::Save, Vec::new()),
        ControlType::ConfigureDevice,
    );
    ack_result(act(&mut pc, DeviceAction::Reboot), ACTION);

    drain(&rig.disc);
    assert!(recv_discovery(&rig.disc, Duration::from_millis(600)).is_none());

    let prober = Pc::new(rig.addr);
    assert!(!prober.probe().active);
}

#[test]
fn unknown_action_is_unsupported() {
    // Property: an action number the simulator does not know gets NACK
    // UNSUPPORTED.
    let (_rig, mut pc) = connected(|_| {});

    let reply = act(
        &mut pc,
        DeviceAction::Other {
            action: 99,
            args: Vec::new(),
        },
    );

    assert_eq!(nack_of(reply), (ReasonCode::Unsupported, 0xFF));
}
