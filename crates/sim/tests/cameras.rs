//! Dead cameras: the `STATUS` bytes, the `NO_FRAMES` event and silent streams.

mod common;

use std::time::Duration;

use common::*;
use protocol::{
    CAMERA_CONFIGURED, CAMERA_FAULT, CAMERA_PRESENT, ControlType, DeviceAction, Event, Header,
    RequestKind, S2C, StatusResult,
};
use sim::CameraBehavior;

/// Status byte of a camera that works.
const WORKING: u8 = CAMERA_PRESENT | CAMERA_CONFIGURED;

/// Camera fault code `NO_FRAMES`.
const NO_FRAMES: u8 = 5;

/// A bit more than the 500 ms after which the AG32 looks at the cameras.
const NOTICE: Duration = Duration::from_millis(900);

/// The camera bytes of a `STATUS` answer.
fn camera_bytes(pc: &mut Pc) -> [u8; 3] {
    let result = ack_result(pc.call(RequestKind::Status), ControlType::Status);

    StatusResult::decode(&result)
        .expect("a status result")
        .cameras
}

/// The `CAMERA_FAULT` events among `messages`, as (camera, fault).
fn camera_faults(messages: &[(Header, S2C)]) -> Vec<(u8, u8)> {
    messages
        .iter()
        .filter_map(|(_, message)| match message {
            S2C::Event {
                event: Event::CameraFault { camera, fault },
                ..
            } => Some((*camera, *fault)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_silent_camera_is_faulted_and_reported_after_a_start() {
    // Property: a camera without frames reads present and configured until a
    // start; 500 ms later it is faulted, reported once with NO_FRAMES and
    // never sends a record. Only an AG32 reboot brings it back, and the next
    // start notices it again.
    let (rig, mut pc) = connected(|c| c.cameras[1] = CameraBehavior::NoFrames);

    assert_eq!(camera_bytes(&mut pc), [WORKING; 3]);

    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    let messages = pc.collect_unsolicited(NOTICE);

    assert_eq!(camera_faults(&messages), vec![(1, NO_FRAMES)]);
    assert_eq!(
        camera_bytes(&mut pc),
        [WORKING, WORKING | CAMERA_FAULT, WORKING]
    );
    let sent = rig.sim.stats().records_sent;
    assert!(sent[0] > 0 && sent[2] > 0, "{sent:?}");
    assert_eq!(sent[1], 0);

    // Already out: a restart reports nothing new.
    assert!(matches!(
        pc.call(RequestKind::Restart),
        S2C::EpochStarted { .. }
    ));
    assert!(camera_faults(&pc.collect_unsolicited(NOTICE)).is_empty());

    // The AG32 forgets it with a reboot and finds it again at the next start.
    let reboot = RequestKind::DeviceAction(DeviceAction::RebootAg32);
    assert!(matches!(pc.call(reboot), S2C::Ack { .. }));
    // The ACK comes at once; the AG32 is back with AG32_REBOOTED.
    let rebooted = pc
        .collect_unsolicited(NOTICE)
        .into_iter()
        .any(|(_, message)| {
            matches!(
                message,
                S2C::Event {
                    event: Event::Ag32Rebooted { .. },
                    ..
                }
            )
        });
    assert!(rebooted);
    assert_eq!(camera_bytes(&mut pc), [WORKING; 3]);

    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    let messages = pc.collect_unsolicited(NOTICE);

    assert_eq!(camera_faults(&messages), vec![(1, NO_FRAMES)]);
}

#[test]
fn a_camera_that_failed_its_bring_up_shows_only_in_status() {
    // Property: a camera that failed at boot is faulted and not configured
    // from the start, sends no record, and is not announced (that happened
    // before any PC connected).
    let (rig, mut pc) = connected(|c| c.cameras[2] = CameraBehavior::BringUpFailed);

    assert_eq!(camera_bytes(&mut pc), [WORKING, WORKING, CAMERA_FAULT]);

    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    let messages = pc.collect_unsolicited(NOTICE);

    assert!(camera_faults(&messages).is_empty());
    let sent = rig.sim.stats().records_sent;
    assert!(sent[0] > 0 && sent[1] > 0, "{sent:?}");
    assert_eq!(sent[2], 0);
}
