//! The capture profile: which values a push sends, in which order, and what
//! the record of the device's saved copy says.

use std::collections::BTreeMap;

use lunatrack_lib::profile::{
    DeviceCopy, ProfileBook, Values, first_values, needs_restart, push_requests, saved_keys,
    saved_values,
};
use protocol::{ConfigEntry, TARGET_GLOBAL, capture_param as cp};

const DEVICE: &str = "0011223344556677";

/// Every saved key at its factory default.
fn defaults() -> Values {
    saved_keys()
        .into_iter()
        .map(|key| {
            let def = protocol::CAPTURE_PARAMS
                .iter()
                .find(|def| def.id == key.0)
                .expect("known parameter");

            (key, def.default)
        })
        .collect()
}

fn params(entries: &[ConfigEntry]) -> Vec<u8> {
    entries.iter().map(ConfigEntry::param).collect()
}

#[test]
fn the_saved_keys_are_the_writable_values_without_raw_reg_and_test_pattern() {
    // Property: 4 global and 19 per camera; the test pattern is a diagnostic,
    // which must not come back on the next connection.
    let keys = saved_keys();

    assert_eq!(keys.len(), 4 + 3 * 19);
    assert!(!keys.iter().any(|key| key.0 == cp::RAW_REG));
    assert!(!keys.iter().any(|key| key.0 == cp::TEST_PATTERN));
    assert!(!keys.iter().any(|key| key.0 == cp::ACTUAL_GAIN));
    assert!(keys.contains(&(cp::TURBO_ENABLE, TARGET_GLOBAL)));
    assert!(keys.contains(&(cp::FLIP_X, 2)));
}

#[test]
fn an_equal_device_needs_no_push() {
    // Property: nothing goes out when the device already runs the profile.
    assert!(push_requests(&defaults(), &defaults()).is_empty());
}

#[test]
fn a_push_sends_only_differences_globals_first_one_request_per_target() {
    // Property: differences group by target, the global target leads, and
    // values equal on both sides stay out.
    let device = defaults();
    let mut profile = device.clone();
    profile.insert((cp::GAIN, 1), 40);
    profile.insert((cp::LED_POLICY, TARGET_GLOBAL), 2);
    profile.insert((cp::FLIP_Y, 1), 1);

    let requests = push_requests(&profile, &device);

    assert_eq!(requests.len(), 2);
    assert_eq!(params(&requests[0]), vec![cp::LED_POLICY]);
    assert_eq!(requests[1].len(), 2);
    assert!(requests[1].contains(&ConfigEntry::numeric(cp::GAIN, 1, 40)));
    assert!(requests[1].contains(&ConfigEntry::numeric(cp::FLIP_Y, 1, 1)));
}

#[test]
fn the_crop_window_goes_whole_and_before_what_it_bounds() {
    // Property: a scale change carries the window, or the device would
    // re-centre it; the scale comes before the window it bounds.
    let device = defaults();
    let mut profile = device.clone();
    profile.insert((cp::ROI_SCALE, 0), 1);
    profile.insert((cp::EXPOSURE_US, 0), 8000);

    let requests = push_requests(&profile, &device);

    assert_eq!(
        params(&requests[0]),
        vec![cp::ROI_SCALE, cp::ROI_X, cp::ROI_Y, cp::EXPOSURE_US]
    );
}

#[test]
fn a_frame_rate_target_goes_after_its_unlock() {
    // Property: the device checks a target above 60 against the unlock in
    // effect after the request, so the unlock goes along and first.
    let device = defaults();
    let mut profile = device.clone();
    profile.insert((cp::FPS_TARGET, 2), 120);

    let requests = push_requests(&profile, &device);

    assert_eq!(params(&requests[0]), vec![cp::FPS_UNLOCK, cp::FPS_TARGET]);
}

#[test]
fn values_only_the_device_has_are_left_alone() {
    // Property: a parameter a profile does not know is not sent.
    let device = defaults();
    let mut profile = device.clone();
    profile.remove(&(cp::DENOISE, 0));

    assert!(push_requests(&profile, &device).is_empty());
}

#[test]
fn a_new_device_gets_the_apps_own_defaults_of_the_face_camera() {
    // Property: only the face camera's flicker differs from the factory. A value
    // the profile or the device already has stays, and so does a firmware without
    // the parameter.
    let face = (cp::ANTI_BANDING, 2);
    let none = Values::new();

    assert_eq!(
        first_values(&none, &defaults()),
        BTreeMap::from([(face, 60)])
    );
    assert!(first_values(&BTreeMap::from([(face, 0)]), &defaults()).is_empty());

    let mut chosen = defaults();
    chosen.insert(face, 50);
    assert!(first_values(&none, &chosen).is_empty());

    chosen.remove(&face);
    assert!(first_values(&none, &chosen).is_empty());
}

#[test]
fn the_parameter_table_names_the_face_cameras_default() {
    // Property: Reset in the UI reads the same default a new device gets.
    for spec in lunatrack_lib::config::param_specs().capture {
        let expected = if spec.id == cp::ANTI_BANDING {
            60
        } else {
            spec.default
        };

        assert_eq!(spec.face_default, expected, "{}", spec.name);
    }
}

#[test]
fn restarts_follow_the_stopped_parameters_and_the_window() {
    // Property: the gated values restart capture, live ones do not.
    assert!(needs_restart(cp::TURBO_ENABLE));
    assert!(needs_restart(cp::ROI_X));
    assert!(needs_restart(cp::HBLANK_PIXELS));
    assert!(!needs_restart(cp::GAIN));
    assert!(!needs_restart(cp::LED_POLICY));
}

#[test]
fn replies_keep_only_saved_values() {
    // Property: read-only figures and RAW_REG never enter the profile.
    let values = saved_values(&[
        ConfigEntry::numeric(cp::GAIN, 0, 30),
        ConfigEntry::numeric(cp::ACTUAL_GAIN, 0, 99),
        ConfigEntry::numeric(cp::RAW_REG, 0, 1),
    ]);

    assert_eq!(values, BTreeMap::from([((cp::GAIN, 0), 30)]));
}

#[test]
fn the_device_copy_follows_the_last_save() {
    // Property: unknown before any save, the same right after, older after a
    // later change, and the same again once the change is undone.
    let mut book = ProfileBook::default();
    book.adopt(DEVICE, &defaults());

    assert_eq!(book.devices[DEVICE].device_copy(), DeviceCopy::Unknown);

    book.record_saved(DEVICE);
    assert_eq!(book.devices[DEVICE].device_copy(), DeviceCopy::Same);

    assert!(book.adopt(DEVICE, &BTreeMap::from([((cp::GAIN, 0), 40)])));
    assert_eq!(book.devices[DEVICE].device_copy(), DeviceCopy::Older);

    book.adopt(DEVICE, &BTreeMap::from([((cp::GAIN, 0), 20)]));
    assert_eq!(book.devices[DEVICE].device_copy(), DeviceCopy::Same);
}

#[test]
fn the_book_survives_a_round_trip_and_a_bad_file_gives_an_empty_one() {
    // Property: what is saved loads back; garbage never stops the app.
    let dir = std::env::temp_dir().join(format!("lunatrack-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let mut book = ProfileBook {
        auto_save: true,
        ..ProfileBook::default()
    };
    book.adopt(DEVICE, &defaults());
    book.save(&dir).expect("save");

    assert_eq!(ProfileBook::load(&dir), book);

    std::fs::write(dir.join("capture_profiles.json"), "{ not json").expect("write");
    assert_eq!(ProfileBook::load(&dir), ProfileBook::default());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_with_a_test_pattern_loses_it() {
    // Property: files of the first builds hold the pattern; neither the values
    // nor the record of the device's copy keep it.
    let dir =
        std::env::temp_dir().join(format!("lunatrack-profile-pattern-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let mut old = ProfileBook::default();
    old.adopt(
        DEVICE,
        &BTreeMap::from([((cp::GAIN, 0), 30), ((cp::TEST_PATTERN, 0), 1)]),
    );
    old.record_saved(DEVICE);
    old.save(&dir).expect("save");

    let book = ProfileBook::load(&dir);
    let profile = &book.devices[DEVICE];

    assert_eq!(profile.values(), BTreeMap::from([((cp::GAIN, 0), 30)]));
    assert_eq!(profile.device_copy(), DeviceCopy::Same);

    let _ = std::fs::remove_dir_all(&dir);
}
