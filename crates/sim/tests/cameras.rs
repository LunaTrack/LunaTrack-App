//! Dead cameras: the `STATUS` bytes, the reconnection events and silent streams.

mod common;

use std::time::Duration;

use common::*;
use protocol::{
    CAMERA_CONFIGURED, CAMERA_FAULT, CAMERA_PRESENT, CAMERA_RECONNECTING, ControlType,
    DeviceAction, Event, Header, RequestKind, S2C, StatusResult,
};
use sim::CameraBehavior;

/// Status byte of a camera that works.
const WORKING: u8 = CAMERA_PRESENT | CAMERA_CONFIGURED;

/// Camera fault codes `NOT_FOUND` and `NO_FRAMES`.
const NOT_FOUND: u8 = 1;
const NO_FRAMES: u8 = 5;

/// The status byte of a camera that could not be reconnected.
const LOST: u8 = CAMERA_PRESENT | CAMERA_FAULT | (NO_FRAMES << 4);

/// A bit more than the 500 ms after which the AG32 leaves a silent camera out.
const NOTICE: Duration = Duration::from_millis(900);

/// How long the tests let the AG32 try before it faults the camera. The test
/// waits for the notice and for this in turn.
const RECONNECT_MS: u64 = 1000;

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

/// The `CAMERA_RECONNECT` events among `messages`, as (camera, state).
fn reconnects(messages: &[(Header, S2C)]) -> Vec<(u8, u8)> {
    messages
        .iter()
        .filter_map(|(_, message)| match message {
            S2C::Event {
                event: Event::CameraReconnect { camera, state },
                ..
            } => Some((*camera, *state)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_camera_that_comes_back_joins_the_running_epoch() {
    // Property: a camera that goes silent during capture is reported as
    // reconnecting, and once it works it streams again in the same epoch
    // without a new start; a fault in between is cleared the same way.
    let (rig, mut pc) = connected(|c| c.reconnect_ms = RECONNECT_MS);
    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    let epoch = rig.sim.stats().epoch;
    assert!(reconnects(&pc.collect_unsolicited(NOTICE)).is_empty());

    // Out for less than the time to the fault.
    rig.sim.set_camera(1, CameraBehavior::NoFrames);
    let messages = pc.collect_unsolicited(NOTICE);
    assert_eq!(reconnects(&messages), vec![(1, 1)]);
    assert!(camera_faults(&messages).is_empty());
    assert_eq!(
        camera_bytes(&mut pc),
        [WORKING, CAMERA_PRESENT | CAMERA_RECONNECTING, WORKING]
    );

    let silent = rig.sim.stats().records_sent[1];
    rig.sim.set_camera(1, CameraBehavior::Working);
    assert_eq!(reconnects(&pc.collect_unsolicited(NOTICE)), vec![(1, 0)]);
    assert_eq!(camera_bytes(&mut pc), [WORKING; 3]);
    assert!(rig.sim.stats().records_sent[1] > silent);

    // Out for longer: faulted, and still back without a start.
    rig.sim.set_camera(1, CameraBehavior::NoFrames);
    let messages = pc.collect_unsolicited(NOTICE + Duration::from_millis(RECONNECT_MS));
    assert_eq!(reconnects(&messages), vec![(1, 1)]);
    assert_eq!(camera_faults(&messages), vec![(1, NO_FRAMES)]);
    assert_eq!(camera_bytes(&mut pc), [WORKING, LOST, WORKING]);

    rig.sim.set_camera(1, CameraBehavior::Working);
    assert_eq!(reconnects(&pc.collect_unsolicited(NOTICE)), vec![(1, 0)]);
    assert_eq!(camera_bytes(&mut pc), [WORKING; 3]);
    assert_eq!(rig.sim.stats().epoch, epoch);
}

#[test]
fn a_silent_camera_is_faulted_and_reported_after_a_start() {
    // Property: a camera without frames reads present and configured until a
    // start; it is then reported as reconnecting, faulted with NO_FRAMES when
    // that fails, each once, and never sends a record. An AG32 reboot forgets
    // it, and the next start notices it again.
    let (rig, mut pc) = connected(|c| {
        c.cameras[1] = CameraBehavior::NoFrames;
        c.reconnect_ms = RECONNECT_MS;
    });
    let noticed = NOTICE + Duration::from_millis(RECONNECT_MS);

    assert_eq!(camera_bytes(&mut pc), [WORKING; 3]);

    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));
    let messages = pc.collect_unsolicited(noticed);

    assert_eq!(reconnects(&messages), vec![(1, 1)]);
    assert_eq!(camera_faults(&messages), vec![(1, NO_FRAMES)]);
    assert_eq!(camera_bytes(&mut pc), [WORKING, LOST, WORKING]);
    let sent = rig.sim.stats().records_sent;
    assert!(sent[0] > 0 && sent[2] > 0, "{sent:?}");
    assert_eq!(sent[1], 0);

    // Already out: a restart reports nothing new.
    assert!(matches!(
        pc.call(RequestKind::Restart),
        S2C::EpochStarted { .. }
    ));
    let messages = pc.collect_unsolicited(noticed);
    assert!(reconnects(&messages).is_empty());
    assert!(camera_faults(&messages).is_empty());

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
    let messages = pc.collect_unsolicited(noticed);

    assert_eq!(camera_faults(&messages), vec![(1, NO_FRAMES)]);
}

#[test]
fn a_camera_that_failed_its_bring_up_shows_only_in_status() {
    // Property: a camera that failed at boot is faulted and not configured
    // from the start, sends no record, and is not announced (that happened
    // before any PC connected).
    let (rig, mut pc) = connected(|c| c.cameras[2] = CameraBehavior::BringUpFailed);

    assert_eq!(
        camera_bytes(&mut pc),
        [WORKING, WORKING, CAMERA_FAULT | (NOT_FOUND << 4)]
    );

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
