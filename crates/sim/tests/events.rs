//! Unsolicited `LOG` and `EVENT` messages.

mod common;

use std::time::Duration;

use common::*;
use protocol::{
    ConfigEntry, ConfigOp, ControlType, Header, LogLevel, LogSource, RequestKind, S2C,
    TARGET_GLOBAL, device_param as dp,
};

/// How long a test listens for unsolicited messages.
const LISTEN: Duration = Duration::from_millis(400);

/// Sets the device log settings.
fn set_logging(pc: &mut Pc, forward: i32, c5_level: i32, ag32_level: i32) {
    let entry = |param, value| ConfigEntry::numeric(param, TARGET_GLOBAL, value);

    let reply = pc.configure_device(
        ConfigOp::Set,
        vec![
            entry(dp::LOG_FORWARD, forward),
            entry(dp::LOG_LEVEL_C5, c5_level),
            entry(dp::LOG_LEVEL_AG32, ag32_level),
        ],
    );
    configure_result(reply, ControlType::ConfigureDevice);
}

/// The text of a `LOG` message, if it is one.
fn log_text(message: &S2C) -> Option<&str> {
    match message {
        S2C::Log(line) => std::str::from_utf8(&line.text).ok(),
        _ => None,
    }
}

#[test]
fn log_and_event_use_their_own_increasing_txids() {
    // Property: LOG and EVENT arrive with flags 0, attempt 1, a verified
    // trailer and txids that count 1, 2, 3, ... from the connection start,
    // independent of the request txids; a new connection counts from 1 again.
    let (rig, mut pc) = connected(|_| {});

    // Three debug lines for the three changed settings come first. Each step
    // is collected before the next request, because waiting for a reply
    // discards the unsolicited messages that arrive meanwhile.
    set_logging(&mut pc, 3, 3, 3);
    let mut messages = pc.collect_unsolicited(LISTEN);
    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    messages.extend(pc.collect_unsolicited(LISTEN));
    assert!(matches!(pc.call(RequestKind::Stop), S2C::Ack { .. }));
    messages.extend(pc.collect_unsolicited(LISTEN));

    let txids: Vec<u32> = messages.iter().map(|(header, _)| header.txid).collect();
    let expected: Vec<u32> = (1..=txids.len() as u32).collect();

    assert_eq!(txids, expected);
    assert!(txids.len() >= 5, "got {txids:?}");
    for (header, _) in &messages {
        assert_eq!(header.flags, 0);
        assert_eq!(header.attempt, 1);
    }

    let texts: Vec<&str> = messages.iter().filter_map(|(_, m)| log_text(m)).collect();
    assert!(texts.contains(&"capture started epoch 1"));
    assert!(texts.contains(&"capture stopped"));
    assert!(texts.iter().any(|t| t.contains("LOG_FORWARD")));

    // The second connection restarts its own counter; the log settings are
    // device settings and stay.
    let mut second = take_over(&rig);
    assert!(matches!(
        second.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    let (header, message): (Header, S2C) = second.next_unsolicited(WAIT).expect("a LOG line");
    assert_eq!(header.txid, 1);
    assert_eq!(log_text(&message), Some("capture started epoch 2"));
}

#[test]
fn log_lines_follow_the_forward_mask_and_level() {
    // Property: nothing is sent while LOG_FORWARD is 0; with the C5 bit and
    // level warning, info lines stay back; at info they arrive with the C5
    // source and info level.
    let (_rig, mut pc) = connected(|_| {});

    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    assert!(pc.collect_unsolicited(LISTEN).is_empty());

    set_logging(&mut pc, 1, 1, 3);
    assert!(matches!(
        pc.call(RequestKind::Restart),
        S2C::EpochStarted { .. }
    ));
    assert!(pc.collect_unsolicited(LISTEN).is_empty());

    set_logging(&mut pc, 1, 2, 3);
    assert!(matches!(
        pc.call(RequestKind::Restart),
        S2C::EpochStarted { .. }
    ));
    let messages = pc.collect_unsolicited(LISTEN);

    assert_eq!(messages.len(), 1, "got {messages:?}");
    match &messages[0].1 {
        S2C::Log(line) => {
            assert_eq!(line.source, LogSource::C5);
            assert_eq!(line.level, LogLevel::Info);
            assert_eq!(line.dropped, 0);
            assert_eq!(line.text, b"capture started epoch 3");
        }
        other => panic!("expected LOG, got {other:?}"),
    }
}
