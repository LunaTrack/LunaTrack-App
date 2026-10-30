//! Configure requests of both domains.

mod common;

use common::*;
use protocol::{
    CONFIRM_VALUE, ConfigEntry, ConfigOp, ControlType, PARAM_WILDCARD, ReasonCode, RequestKind,
    S2C, TARGET_GLOBAL, capture_param as cp, device_param as dp,
};

const CAPTURE: ControlType = ControlType::ConfigureCapture;
const DEVICE: ControlType = ControlType::ConfigureDevice;

/// A numeric entry.
fn num(param: u8, target: u8, value: i32) -> ConfigEntry {
    ConfigEntry::numeric(param, target, value)
}

/// A wildcard `GET` entry for `target`.
fn wildcard(target: u8) -> ConfigEntry {
    num(PARAM_WILDCARD, target, 0)
}

#[test]
fn wildcard_get_expands_to_every_parameter_of_the_target() {
    // Property: a wildcard GET returns each parameter of its target, with the
    // read-only ones, without RAW_REG and CONFIRM, plus the name string.
    let (_rig, mut pc) = connected(|_| {});

    // Global capture parameters, at their (rounded) defaults.
    let global = configure_result(
        pc.configure_capture(ConfigOp::Get, vec![wildcard(TARGET_GLOBAL)]),
        CAPTURE,
    );
    assert_eq!(numeric_values(&global), vec![24_615, 20_000, 1]);

    // A camera: 18 settings plus three read-only values.
    let camera = configure_result(
        pc.configure_capture(ConfigOp::Get, vec![wildcard(1)]),
        CAPTURE,
    );
    assert_eq!(camera.entries.len(), 21);
    assert!(camera.entries.iter().all(|e| e.param() != cp::RAW_REG));
    assert_eq!(value_of(&camera, cp::CHIP_ID, 1), 0x9B);
    assert_eq!(value_of(&camera, cp::GAIN, 1), 20);
    assert_eq!(value_of(&camera, cp::ACTUAL_GAIN, 1), 20);
    assert_eq!(
        value_of(&camera, cp::ACTUAL_EXPOSURE_US, 1),
        value_of(&camera, cp::EXPOSURE_US, 1)
    );

    // The device domain: ten numbers, then the name; no CONFIRM.
    let device = configure_result(
        pc.configure_device(ConfigOp::Get, vec![wildcard(TARGET_GLOBAL)]),
        DEVICE,
    );
    assert_eq!(device.entries.len(), 11);
    assert!(device.entries.iter().all(|e| e.param() != dp::CONFIRM));
    assert_eq!(
        device.entries.last(),
        Some(&ConfigEntry::text(dp::DEVICE_NAME, "facial-sim"))
    );

    // Entries come back in request order; a string GET sends L = 0.
    let mixed = configure_result(
        pc.configure_device(
            ConfigOp::Get,
            vec![
                ConfigEntry::text(dp::DEVICE_NAME, ""),
                num(dp::LOG_LEVEL_C5, TARGET_GLOBAL, 0),
            ],
        ),
        DEVICE,
    );
    assert_eq!(
        mixed.entries[0],
        ConfigEntry::text(dp::DEVICE_NAME, "facial-sim")
    );
    assert_eq!(value_of(&mixed, dp::LOG_LEVEL_C5, TARGET_GLOBAL), 2);
}

#[test]
fn set_reports_the_values_after_hardware_rounding() {
    // Property: SET answers the achieved clock, the exposure rounded to rows
    // at that clock, and the clamped LED duty.
    let (_rig, mut pc) = connected(|_| {});

    let reply = pc.configure_capture(
        ConfigOp::Set,
        vec![
            num(cp::XCLK_KHZ, TARGET_GLOBAL, 24_000),
            num(cp::EXPOSURE_US, 2, 8000),
            num(cp::LED_DUTY, 0, 900),
        ],
    );
    let result = configure_result(reply, CAPTURE);
    assert_eq!(numeric_values(&result), vec![24_615, 7963, 500]);

    // The rows follow the clock of the same request: 100 us per row at 20 MHz.
    let reply = pc.configure_capture(
        ConfigOp::Set,
        vec![
            num(cp::EXPOSURE_US, 0, 8000),
            num(cp::XCLK_KHZ, TARGET_GLOBAL, 20_000),
        ],
    );
    let result = configure_result(reply, CAPTURE);
    assert_eq!(numeric_values(&result), vec![8000, 20_000]);

    // The new values stick.
    let got = configure_result(
        pc.configure_capture(ConfigOp::Get, vec![num(cp::EXPOSURE_US, 2, 0)]),
        CAPTURE,
    );
    assert_eq!(numeric_values(&got), vec![7963]);
}

#[test]
fn invalid_entries_name_their_index_and_apply_nothing() {
    // Property: one bad entry refuses the whole SET with INVALID_PARAM and its
    // index in detail; nothing before it is applied.
    let (_rig, mut pc) = connected(|_| {});

    let bad_requests = [
        // Out of range at index 1.
        (vec![num(cp::GAIN, 0, 30), num(cp::GAIN, 1, 100)], 1),
        // Read-only at index 2.
        (
            vec![
                num(cp::GAIN, 0, 30),
                num(cp::GAIN, 1, 31),
                num(cp::CHIP_ID, 0, 1),
            ],
            2,
        ),
        // Unknown parameter, wrong targets, wildcard in SET, wrong entry form.
        (vec![num(0x7E, 0, 1)], 0),
        (vec![num(cp::GAIN, TARGET_GLOBAL, 20)], 0),
        (vec![num(cp::XCLK_KHZ, 0, 20_000)], 0),
        (vec![num(cp::GAIN, 0, 30), wildcard(0)], 1),
        (vec![ConfigEntry::text(cp::GAIN, "x")], 0),
        // ANTI_BANDING allows only 0, 50 and 60.
        (vec![num(cp::ANTI_BANDING, 0, 55)], 0),
    ];

    for (entries, index) in bad_requests {
        let reply = pc.configure_capture(ConfigOp::Set, entries.clone());

        assert_eq!(
            nack_of(reply),
            (ReasonCode::InvalidParam, index),
            "{entries:?}"
        );
    }

    let got = configure_result(
        pc.configure_capture(
            ConfigOp::Get,
            vec![num(cp::GAIN, 0, 0), num(cp::GAIN, 1, 0)],
        ),
        CAPTURE,
    );
    assert_eq!(numeric_values(&got), vec![20, 20]);
}

#[test]
fn stopped_parameters_change_only_while_capture_is_stopped() {
    // Property: a stopped parameter set to a different value while capture
    // runs is INVALID_STATE with its index; the same value and live
    // parameters are fine; RESET obeys the same rule.
    let (_rig, mut pc) = connected(|_| {});

    // While stopped the clock may change.
    let first = pc.configure_capture(
        ConfigOp::Set,
        vec![num(cp::XCLK_KHZ, TARGET_GLOBAL, 20_000)],
    );
    configure_result(first, CAPTURE);
    assert!(matches!(
        pc.call(RequestKind::Start),
        S2C::EpochStarted { .. }
    ));

    let refused = pc.configure_capture(
        ConfigOp::Set,
        vec![
            num(cp::GAIN, 0, 40),
            num(cp::XCLK_KHZ, TARGET_GLOBAL, 24_000),
        ],
    );
    assert_eq!(nack_of(refused), (ReasonCode::InvalidState, 1));

    // The same value and live parameters are allowed.
    let same = pc.configure_capture(
        ConfigOp::Set,
        vec![
            num(cp::XCLK_KHZ, TARGET_GLOBAL, 20_000),
            num(cp::GAIN, 0, 40),
        ],
    );
    assert_eq!(
        numeric_values(&configure_result(same, CAPTURE)),
        vec![20_000, 40]
    );

    // RESET would bring the clock back to 24,615, which needs capture stopped.
    let reset = pc.configure_capture(ConfigOp::Reset, Vec::new());
    assert_eq!(nack_of(reset), (ReasonCode::InvalidState, 0xFF));
    let reset = pc.configure_capture(ConfigOp::Reset, vec![wildcard(TARGET_GLOBAL)]);
    assert_eq!(nack_of(reset), (ReasonCode::InvalidState, 0));

    // A camera reset does not touch the clock and works while running.
    let reset = pc.configure_capture(ConfigOp::Reset, vec![wildcard(0)]);
    assert_eq!(configure_result(reset, CAPTURE).entries.len(), 1);

    // Stopped again, the full reset goes through.
    assert!(matches!(pc.call(RequestKind::Stop), S2C::Ack { .. }));
    let reset = pc.configure_capture(ConfigOp::Reset, Vec::new());
    assert_eq!(configure_result(reset, CAPTURE).entries.len(), 0);
    let clock = pc.configure_capture(ConfigOp::Get, vec![num(cp::XCLK_KHZ, TARGET_GLOBAL, 0)]);
    assert_eq!(
        numeric_values(&configure_result(clock, CAPTURE)),
        vec![24_615]
    );
}

#[test]
fn lowering_data_encryption_needs_the_confirm_entry() {
    // Property: SET that lowers DATA_ENCRYPTION is DENIED (detail = its
    // entry) without CONFIRM and accepted with it; raising needs nothing;
    // RESET never lowers.
    let (_rig, mut pc) = connected(|_| {});
    let policy = |value| num(dp::DATA_ENCRYPTION, TARGET_GLOBAL, value);
    let confirm = num(dp::CONFIRM, TARGET_GLOBAL, CONFIRM_VALUE as i32);

    // Raising from 1 to 2 is free.
    let raised = pc.configure_device(ConfigOp::Set, vec![policy(2)]);
    assert_eq!(numeric_values(&configure_result(raised, DEVICE)), vec![2]);

    // Lowering without confirmation names the policy entry.
    let denied = pc.configure_device(
        ConfigOp::Set,
        vec![num(dp::LOG_FORWARD, TARGET_GLOBAL, 1), policy(0)],
    );
    assert_eq!(nack_of(denied), (ReasonCode::Denied, 1));

    // RESET restores the other defaults but keeps the policy at 2.
    let reset = pc.configure_device(ConfigOp::Reset, Vec::new());
    configure_result(reset, DEVICE);
    let got = configure_result(pc.configure_device(ConfigOp::Get, vec![policy(0)]), DEVICE);
    assert_eq!(numeric_values(&got), vec![2]);

    // With the confirmation entry anywhere in the request it is accepted.
    let accepted = pc.configure_device(ConfigOp::Set, vec![confirm, policy(0)]);
    let result = configure_result(accepted, DEVICE);
    assert_eq!(numeric_values(&result), vec![0]);
}

#[test]
fn raw_reg_needs_debug_enable_and_reads_back() {
    // Property: RAW_REG is DENIED until DEBUG_ENABLE is 1; then SET stores a
    // register byte and GET returns it in bits 7..0.
    let (_rig, mut pc) = connected(|_| {});
    let register = |value: i32| (1 << 16) | (0x2E << 8) | value;

    let denied = pc.configure_capture(ConfigOp::Set, vec![num(cp::RAW_REG, 0, register(5))]);
    assert_eq!(nack_of(denied), (ReasonCode::Denied, 0));

    configure_result(
        pc.configure_device(ConfigOp::Set, vec![num(dp::DEBUG_ENABLE, TARGET_GLOBAL, 1)]),
        DEVICE,
    );
    let set = pc.configure_capture(ConfigOp::Set, vec![num(cp::RAW_REG, 0, register(5))]);
    configure_result(set, CAPTURE);

    // The request's low byte is ignored; the stored byte comes back.
    let got = pc.configure_capture(ConfigOp::Get, vec![num(cp::RAW_REG, 0, register(0xFF))]);
    assert_eq!(
        numeric_values(&configure_result(got, CAPTURE)),
        vec![register(5)]
    );

    // The same register on another camera, and another register, read 0.
    let other = pc.configure_capture(
        ConfigOp::Get,
        vec![
            num(cp::RAW_REG, 1, register(0)),
            num(cp::RAW_REG, 0, 0x0100),
        ],
    );
    assert_eq!(
        numeric_values(&configure_result(other, CAPTURE)),
        vec![register(0), 0x0100]
    );
}

#[test]
fn save_and_reset_manage_the_boot_defaults() {
    // Property: SAVE and RESET without entries answer count 0; SAVE with
    // entries is malformed; RESET with a camera wildcard restores only that
    // camera.
    let (_rig, mut pc) = connected(|_| {});

    configure_result(
        pc.configure_capture(
            ConfigOp::Set,
            vec![num(cp::GAIN, 0, 40), num(cp::GAIN, 1, 41)],
        ),
        CAPTURE,
    );
    let save = configure_result(pc.configure_capture(ConfigOp::Save, Vec::new()), CAPTURE);
    assert_eq!((save.op, save.entries.len()), (ConfigOp::Save, 0));

    let bad = pc.configure_capture(ConfigOp::Save, vec![num(cp::GAIN, 0, 1)]);
    assert_eq!(nack_of(bad), (ReasonCode::InvalidParam, 0));

    configure_result(
        pc.configure_capture(
            ConfigOp::Set,
            vec![num(cp::GAIN, 0, 50), num(cp::GAIN, 1, 51)],
        ),
        CAPTURE,
    );
    configure_result(
        pc.configure_capture(ConfigOp::Reset, vec![wildcard(0)]),
        CAPTURE,
    );

    let got = configure_result(
        pc.configure_capture(
            ConfigOp::Get,
            vec![num(cp::GAIN, 0, 0), num(cp::GAIN, 1, 0)],
        ),
        CAPTURE,
    );
    assert_eq!(numeric_values(&got), vec![20, 51]);
}

#[test]
fn device_name_is_validated_and_shows_in_discovery() {
    // Property: DEVICE_NAME takes 1 to 32 bytes and the new name appears in
    // the DISCOVERY answer to a PROBE.
    let (rig, mut pc) = connected(|_| {});
    let name = |text: &str| vec![ConfigEntry::text(dp::DEVICE_NAME, text)];

    let empty = pc.configure_device(ConfigOp::Set, name(""));
    assert_eq!(nack_of(empty), (ReasonCode::InvalidParam, 0));
    let long = pc.configure_device(ConfigOp::Set, name(&"x".repeat(33)));
    assert_eq!(nack_of(long), (ReasonCode::InvalidParam, 0));

    let set = configure_result(pc.configure_device(ConfigOp::Set, name("renamed")), DEVICE);
    assert_eq!(set.entries, name("renamed"));

    let other = Pc::new(rig.addr);
    assert_eq!(other.probe().name, "renamed");
}
