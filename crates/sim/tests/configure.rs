//! Configure requests of both domains.

mod common;

use common::*;
use protocol::{
    CONFIRM_VALUE, ConfigEntry, ConfigOp, ControlType, DeviceAction, PARAM_WILDCARD, ReasonCode,
    RequestKind, S2C, TARGET_GLOBAL, capture_param as cp, device_param as dp,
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
    assert_eq!(numeric_values(&global), vec![24_615, 20_000, 1, 0]);

    // A camera: 20 settings plus six read-only values.
    let camera = configure_result(
        pc.configure_capture(ConfigOp::Get, vec![wildcard(1)]),
        CAPTURE,
    );
    assert_eq!(camera.entries.len(), 26);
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
        Some(&ConfigEntry::text(dp::DEVICE_NAME, "lunatrack-sim"))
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
        ConfigEntry::text(dp::DEVICE_NAME, "lunatrack-sim")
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
            num(cp::XCLK_KHZ, TARGET_GLOBAL, 23_000),
            num(cp::EXPOSURE_US, 2, 8000),
            num(cp::LED_DUTY, 0, 900),
        ],
    );
    let result = configure_result(reply, CAPTURE);
    assert_eq!(numeric_values(&result), vec![22_857, 7963, 500]);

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
        // FPS_TARGET allows 0 and 30 to 200 only.
        (vec![num(cp::FPS_TARGET, 0, 20)], 0),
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
fn wifi_tx_power_stays_within_the_limit_of_the_band() {
    // Property: 19 dBm holds only on 2.4 GHz alone; elsewhere the value in
    // effect is 18, and a band change lowers a power already set.
    let (_rig, mut pc) = connected(|_| {});
    let power = |value| num(dp::WIFI_TX_POWER, TARGET_GLOBAL, value);
    let band = |value| num(dp::WIFI_BAND, TARGET_GLOBAL, value);

    let five = pc.configure_device(ConfigOp::Set, vec![power(19)]);
    assert_eq!(numeric_values(&configure_result(five, DEVICE)), vec![18]);

    let two = pc.configure_device(ConfigOp::Set, vec![band(1), power(19)]);
    assert_eq!(numeric_values(&configure_result(two, DEVICE)), vec![1, 19]);

    let both = pc.configure_device(ConfigOp::Set, vec![band(2)]);
    configure_result(both, DEVICE);
    let got = configure_result(pc.configure_device(ConfigOp::Get, vec![power(0)]), DEVICE);
    assert_eq!(numeric_values(&got), vec![18]);

    // Above every band's limit is out of range.
    let refused = pc.configure_device(ConfigOp::Set, vec![power(20)]);
    assert_eq!(nack_of(refused), (ReasonCode::InvalidParam, 0));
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

/// Restarts the device, so only saved values remain, and connects again.
fn reboot_and_reconnect(rig: &Rig, mut pc: Pc) -> Pc {
    let reply = pc.call(RequestKind::DeviceAction(DeviceAction::Reboot));
    ack_result(reply, ControlType::DeviceAction);
    std::thread::sleep(RESTART_WAIT);

    reconnect(rig)
}

/// `GET` of one value of the capture domain.
fn capture_value(pc: &mut Pc, param: u8, target: u8) -> i32 {
    let result = configure_result(
        pc.configure_capture(ConfigOp::Get, vec![num(param, target, 0)]),
        CAPTURE,
    );

    numeric_values(&result)[0]
}

#[test]
fn a_named_save_keeps_every_other_saved_value() {
    // Property: after a restart a named camera has its new values, while
    // another camera and an unnamed parameter have what was stored before,
    // not the factory values or their unsaved changes.
    let (rig, mut pc) = connected(|_| {});

    configure_result(
        pc.configure_capture(
            ConfigOp::Set,
            vec![num(cp::GAIN, 0, 30), num(cp::GAIN, 2, 31)],
        ),
        CAPTURE,
    );
    configure_result(pc.configure_capture(ConfigOp::Save, Vec::new()), CAPTURE);

    configure_result(
        pc.configure_capture(
            ConfigOp::Set,
            vec![
                num(cp::GAIN, 0, 40),
                num(cp::GAIN, 1, 41),
                num(cp::GAIN, 2, 42),
                num(cp::CONTRAST, 2, 150),
            ],
        ),
        CAPTURE,
    );
    let save = configure_result(
        pc.configure_capture(ConfigOp::Save, vec![wildcard(1), num(cp::CONTRAST, 2, 0)]),
        CAPTURE,
    );
    assert_eq!((save.op, save.entries.len()), (ConfigOp::Save, 0));

    let mut pc = reboot_and_reconnect(&rig, pc);

    assert_eq!(capture_value(&mut pc, cp::GAIN, 0), 30);
    assert_eq!(capture_value(&mut pc, cp::GAIN, 1), 41);
    assert_eq!(capture_value(&mut pc, cp::CONTRAST, 2), 150);
    assert_eq!(capture_value(&mut pc, cp::GAIN, 2), 31);
}

#[test]
fn saving_part_of_the_window_saves_all_of_it() {
    // Property: ROI_X alone also persists the scale it is valid under, so the
    // saved profile never holds a window its saved scale would refuse.
    let (rig, mut pc) = connected(|_| {});

    configure_result(
        pc.configure_capture(
            ConfigOp::Set,
            vec![
                num(cp::ROI_SCALE, 1, 1),
                num(cp::ROI_X, 1, 400),
                num(cp::ROI_Y, 1, 200),
            ],
        ),
        CAPTURE,
    );
    configure_result(
        pc.configure_capture(ConfigOp::Save, vec![num(cp::ROI_X, 1, 0)]),
        CAPTURE,
    );

    let mut pc = reboot_and_reconnect(&rig, pc);

    assert_eq!(capture_value(&mut pc, cp::ROI_SCALE, 1), 1);
    assert_eq!(capture_value(&mut pc, cp::ROI_X, 1), 400);
    assert_eq!(capture_value(&mut pc, cp::ROI_Y, 1), 200);
}

#[test]
fn a_refused_save_persists_nothing() {
    // Property: one bad entry keeps the valid ones before it from being saved,
    // and detail names the bad one; the same holds for the device domain.
    let (rig, mut pc) = connected(|_| {});

    configure_result(
        pc.configure_capture(ConfigOp::Set, vec![num(cp::GAIN, 0, 40)]),
        CAPTURE,
    );
    configure_result(
        pc.configure_device(
            ConfigOp::Set,
            vec![num(dp::STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 99)],
        ),
        DEVICE,
    );
    let bad = pc.configure_capture(
        ConfigOp::Save,
        vec![num(cp::GAIN, 0, 0), num(cp::RAW_REG, 0, 0)],
    );
    assert_eq!(nack_of(bad), (ReasonCode::InvalidParam, 1));

    let wrong_target = pc.configure_capture(ConfigOp::Save, vec![num(cp::GAIN, TARGET_GLOBAL, 0)]);
    assert_eq!(nack_of(wrong_target), (ReasonCode::InvalidParam, 0));

    let wrong_wildcard = pc.configure_capture(ConfigOp::Save, vec![wildcard(3)]);
    assert_eq!(nack_of(wrong_wildcard), (ReasonCode::InvalidParam, 0));

    let string_entry = pc.configure_capture(
        ConfigOp::Save,
        vec![num(cp::GAIN, 0, 0), ConfigEntry::text(cp::GAIN, "")],
    );
    assert_eq!(nack_of(string_entry), (ReasonCode::InvalidParam, 1));

    let confirm = pc.configure_device(
        ConfigOp::Save,
        vec![
            num(dp::STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 0),
            num(dp::CONFIRM, TARGET_GLOBAL, 0),
        ],
    );
    assert_eq!(nack_of(confirm), (ReasonCode::InvalidParam, 1));

    let mut pc = reboot_and_reconnect(&rig, pc);

    assert_eq!(capture_value(&mut pc, cp::GAIN, 0), 20);

    let device = configure_result(
        pc.configure_device(
            ConfigOp::Get,
            vec![num(dp::STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 0)],
        ),
        DEVICE,
    );
    assert_eq!(numeric_values(&device), vec![32]);
}

#[test]
fn a_named_device_save_keeps_the_other_settings() {
    // Property: saving one device setting leaves an unsaved change of another
    // volatile, and the name is saved through its string entry.
    let (rig, mut pc) = connected(|_| {});

    configure_result(
        pc.configure_device(
            ConfigOp::Set,
            vec![
                num(dp::STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 99),
                num(dp::LOG_FORWARD, TARGET_GLOBAL, 3),
                ConfigEntry::text(dp::DEVICE_NAME, "bench"),
            ],
        ),
        DEVICE,
    );
    configure_result(
        pc.configure_device(
            ConfigOp::Save,
            vec![
                num(dp::STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 0),
                ConfigEntry::text(dp::DEVICE_NAME, ""),
            ],
        ),
        DEVICE,
    );

    let mut pc = reboot_and_reconnect(&rig, pc);
    let values = configure_result(
        pc.configure_device(
            ConfigOp::Get,
            vec![
                num(dp::STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 0),
                num(dp::LOG_FORWARD, TARGET_GLOBAL, 0),
                ConfigEntry::text(dp::DEVICE_NAME, ""),
            ],
        ),
        DEVICE,
    );

    assert_eq!(
        values.entries,
        [
            num(dp::STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 99),
            num(dp::LOG_FORWARD, TARGET_GLOBAL, 0),
            ConfigEntry::text(dp::DEVICE_NAME, "bench"),
        ]
    );
}

#[test]
fn save_and_reset_manage_the_boot_defaults() {
    // Property: SAVE and RESET without entries answer count 0; a SAVE naming
    // something that is no setting is refused; RESET with a camera wildcard
    // restores only that camera.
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

    let bad = pc.configure_capture(ConfigOp::Save, vec![num(cp::ACTUAL_GAIN, 0, 0)]);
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

#[test]
fn a_high_fps_target_needs_the_unlock_of_its_camera() {
    // Property: a target above 60 is refused unless the camera's unlock is in
    // effect after the request, naming the FPS_TARGET entry when the request
    // has one for that camera and the FPS_UNLOCK entry otherwise.
    let (_rig, mut pc) = connected(|_| {});

    // The target alone, after an unrelated entry: the target is entry 1.
    let locked = pc.configure_capture(
        ConfigOp::Set,
        vec![num(cp::GAIN, 1, 30), num(cp::FPS_TARGET, 1, 100)],
    );
    assert_eq!(nack_of(locked), (ReasonCode::InvalidParam, 1));

    // The unlock of another camera does not help.
    let other = pc.configure_capture(
        ConfigOp::Set,
        vec![num(cp::FPS_UNLOCK, 2, 1), num(cp::FPS_TARGET, 1, 100)],
    );
    assert_eq!(nack_of(other), (ReasonCode::InvalidParam, 1));

    // Together they pass, in either order, and 60 never needs the unlock.
    let both = pc.configure_capture(
        ConfigOp::Set,
        vec![num(cp::FPS_TARGET, 1, 100), num(cp::FPS_UNLOCK, 1, 1)],
    );
    assert_eq!(
        numeric_values(&configure_result(both, CAPTURE)),
        vec![100, 1]
    );
    let sixty = pc.configure_capture(ConfigOp::Set, vec![num(cp::FPS_TARGET, 0, 60)]);
    configure_result(sixty, CAPTURE);

    // Taking the unlock away from a target above 60 names the unlock entry,
    // and the target entry when the request carries one.
    let revoke = pc.configure_capture(
        ConfigOp::Set,
        vec![num(cp::GAIN, 1, 30), num(cp::FPS_UNLOCK, 1, 0)],
    );
    assert_eq!(nack_of(revoke), (ReasonCode::InvalidParam, 1));
    let both = pc.configure_capture(
        ConfigOp::Set,
        vec![num(cp::FPS_TARGET, 1, 150), num(cp::FPS_UNLOCK, 1, 0)],
    );
    assert_eq!(nack_of(both), (ReasonCode::InvalidParam, 0));

    // Nothing of the refused requests was applied.
    assert_eq!(capture_value(&mut pc, cp::FPS_TARGET, 1), 100);
    assert_eq!(capture_value(&mut pc, cp::FPS_UNLOCK, 1), 1);
}

#[test]
fn frame_rates_come_from_the_timing_plan() {
    // Property: FRAME_RATE, FRAME_RATE_MAX and READOUT_MODE follow the values
    // in effect: Standard at the defaults, then turbo Wide at 60 frames.
    let (_rig, mut pc) = connected(|_| {});

    // Standard at XCLK 24,615 kHz: 12,307,500 Hz / (2000 / 2 x 500 rows).
    assert_eq!(capture_value(&mut pc, cp::FRAME_RATE, 0), 2461);
    assert_eq!(capture_value(&mut pc, cp::FRAME_RATE_MAX, 0), 7349);
    assert_eq!(capture_value(&mut pc, cp::READOUT_MODE, 0), 0);

    // Turbo with a target on camera 0 only (the vectors' Wide 60 case).
    let reply = pc.configure_capture(
        ConfigOp::Set,
        vec![
            num(cp::TURBO_ENABLE, TARGET_GLOBAL, 1),
            num(cp::FPS_TARGET, 0, 60),
        ],
    );
    configure_result(reply, CAPTURE);

    assert_eq!(capture_value(&mut pc, cp::FRAME_RATE, 0), 6011);
    assert_eq!(capture_value(&mut pc, cp::READOUT_MODE, 0), 2);
    assert_eq!(capture_value(&mut pc, cp::FRAME_RATE_MAX, 0), 7349);

    // A camera without a target keeps its Standard rate under the faster clock.
    let kept = capture_value(&mut pc, cp::FRAME_RATE, 1);
    assert!((2459..=2463).contains(&kept), "kept {kept}");
    assert_eq!(capture_value(&mut pc, cp::READOUT_MODE, 1), 0);

    // XCLK_KHZ is still stored and reported while turbo uses its own clock.
    let reply = pc.configure_capture(
        ConfigOp::Set,
        vec![num(cp::XCLK_KHZ, TARGET_GLOBAL, 20_000)],
    );
    assert_eq!(
        numeric_values(&configure_result(reply, CAPTURE)),
        vec![20_000]
    );
    assert_eq!(capture_value(&mut pc, cp::FRAME_RATE, 0), 6011);
}

#[test]
fn save_covers_the_turbo_parameters() {
    // Property: a restart restores the saved TURBO_ENABLE, FPS_TARGET and
    // FPS_UNLOCK, while unsaved changes of them are lost.
    let (rig, mut pc) = connected(|_| {});

    configure_result(
        pc.configure_capture(
            ConfigOp::Set,
            vec![
                num(cp::TURBO_ENABLE, TARGET_GLOBAL, 1),
                num(cp::FPS_TARGET, 0, 90),
                num(cp::FPS_UNLOCK, 0, 1),
            ],
        ),
        CAPTURE,
    );
    configure_result(pc.configure_capture(ConfigOp::Save, Vec::new()), CAPTURE);

    // Unsaved changes after the SAVE.
    configure_result(
        pc.configure_capture(ConfigOp::Set, vec![num(cp::FPS_TARGET, 1, 45)]),
        CAPTURE,
    );

    let mut pc = reboot_and_reconnect(&rig, pc);

    assert_eq!(capture_value(&mut pc, cp::TURBO_ENABLE, TARGET_GLOBAL), 1);
    assert_eq!(capture_value(&mut pc, cp::FPS_TARGET, 0), 90);
    assert_eq!(capture_value(&mut pc, cp::FPS_UNLOCK, 0), 1);
    assert_eq!(capture_value(&mut pc, cp::FPS_TARGET, 1), 0);
}
