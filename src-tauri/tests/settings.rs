//! UI settings persistence: defaults, normalization and the file format.

use std::path::PathBuf;

use lunatrack_lib::settings::{CameraCrop, SUPPORTED_PALETTES, UiSettings};

/// Removes the temp directory when the test ends, also on a panic.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("lunatrack_settings_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn saved_settings_load_back_unchanged() {
    // Property: what `save` writes is exactly what `load` returns, and no
    // temporary file remains.
    let dir = TempDir::new("round_trip");
    let settings = UiSettings {
        font_scale: 1.15,
        locale: "ko".to_owned(),
        palette: "gruvbox-dark".to_owned(),
        reduce_motion: true,
        developer_mode: true,
        show_landmarks: false,
        ..UiSettings::default()
    };

    settings.save(&dir.0).expect("saves");

    assert_eq!(UiSettings::load(&dir.0), settings);
    assert!(!dir.0.join("ui_settings.json.tmp").exists());
}

#[test]
fn missing_file_gives_defaults() {
    // Property: a first run, with no file yet, starts from the defaults.
    let dir = TempDir::new("missing");

    assert_eq!(UiSettings::load(&dir.0), UiSettings::default());
}

#[test]
fn corrupt_file_gives_defaults() {
    // Property: unparsable content never fails the load; the app starts with defaults.
    let dir = TempDir::new("corrupt");
    std::fs::write(dir.0.join("ui_settings.json"), "{ not json").expect("writes");

    assert_eq!(UiSettings::load(&dir.0), UiSettings::default());
}

#[test]
fn out_of_range_scale_is_clamped() {
    // Property: the font scale is clamped to 0.85..=1.3 on load and on normalize.
    let dir = TempDir::new("scale");
    std::fs::write(dir.0.join("ui_settings.json"), r#"{ "fontScale": 5.0 }"#).expect("writes");
    assert_eq!(UiSettings::load(&dir.0).font_scale, 1.3);

    let small = UiSettings {
        font_scale: 0.1,
        ..UiSettings::default()
    };
    assert_eq!(small.normalized().font_scale, 0.85);

    let nan = UiSettings {
        font_scale: f32::NAN,
        ..UiSettings::default()
    };
    assert_eq!(nan.normalized().font_scale, 1.0);
}

#[test]
fn unknown_locale_falls_back_to_english() {
    // Property: only supported locales survive; anything else becomes "en".
    let settings = UiSettings {
        locale: "xx".to_owned(),
        ..UiSettings::default()
    };
    assert_eq!(settings.normalized().locale, "en");

    let korean = UiSettings {
        locale: "ko".to_owned(),
        ..UiSettings::default()
    };
    assert_eq!(korean.normalized().locale, "ko");
}

#[test]
fn unknown_palette_falls_back_to_the_default() {
    // Property: only palettes the UI has survive, so a file from a newer version
    // never leaves the UI without colors.
    let settings = UiSettings {
        palette: "neon".to_owned(),
        ..UiSettings::default()
    };
    assert_eq!(settings.normalized().palette, "lunatrack");

    for palette in SUPPORTED_PALETTES {
        let settings = UiSettings {
            palette: palette.to_owned(),
            ..UiSettings::default()
        };
        assert_eq!(settings.normalized().palette, palette);
    }
}

#[test]
fn new_crops_show_the_whole_frame_upright() {
    // Property: a new PC starts with the pictures turned upright, as the UI's own
    // defaults do, and the turn survives the range check.
    let crops = UiSettings::default().normalized().camera_crops;

    assert_eq!(crops.map(|crop| crop.angle_deg), [90.0, -90.0, 90.0]);
    assert!(
        crops
            .iter()
            .all(|crop| crop.width == 224.0 && crop.height == 224.0)
    );
}

#[test]
fn camera_crops_are_forced_into_range() {
    // Property: a hand-edited file cannot give the crop a center off the frame, a
    // side that hides the picture or a turn outside half a circle, and a number
    // that isn't finite falls back to the whole frame.
    let mut settings = UiSettings::default();
    settings.camera_crops[1] = CameraCrop {
        center_x: -5.0,
        center_y: f32::NAN,
        width: 9000.0,
        height: 1.0,
        angle_deg: 270.0,
    };

    let crop = settings.normalized().camera_crops[1];

    assert_eq!(
        crop,
        CameraCrop {
            center_x: 0.0,
            center_y: 112.0,
            width: 448.0,
            height: 16.0,
            angle_deg: -90.0,
        }
    );
}

// Property: a file with the old per-camera rotation and zoom loads with the matching
// centered crop, and a camera without one keeps the whole frame.
#[test]
fn old_views_become_centred_crops() {
    let dir = TempDir::new("old_views");
    std::fs::write(
        dir.0.join("ui_settings.json"),
        r##"{"cameraViews":[{"rotationDeg":90,"zoomPercent":200,"padColor":"#000000"},{"rotationDeg":0,"zoomPercent":100,"padColor":"#ff0000"}]}"##,
    )
    .expect("writes");

    let loaded = UiSettings::load(&dir.0);

    assert_eq!(
        loaded.camera_crops[0],
        CameraCrop {
            center_x: 112.0,
            center_y: 112.0,
            width: 112.0,
            height: 112.0,
            angle_deg: -90.0,
        }
    );
    assert_eq!(loaded.camera_crops[1], CameraCrop::default());
    assert_eq!(loaded.camera_crops[2], CameraCrop::default());
}

// Property: when a file has both, the crops win over the old views.
#[test]
fn crops_win_over_old_views() {
    let dir = TempDir::new("crops_win");
    let crop = r#"{"centerX":40,"centerY":40,"width":100,"height":100,"angleDeg":0}"#;
    std::fs::write(
        dir.0.join("ui_settings.json"),
        format!(
            r#"{{"cameraViews":[{{"rotationDeg":90,"zoomPercent":100}}],"cameraCrops":[{crop},{crop},{crop}]}}"#
        ),
    )
    .expect("writes");

    let loaded = UiSettings::load(&dir.0);

    assert!(loaded.camera_crops.iter().all(|kept| kept.center_x == 40.0));
}

#[test]
fn missing_and_unknown_fields_are_tolerated() {
    // Property: a file from another version loads: absent fields default and
    // extra fields are ignored.
    let dir = TempDir::new("fields");
    std::fs::write(
        dir.0.join("ui_settings.json"),
        r#"{ "reduceMotion": true, "theme": "neon" }"#,
    )
    .expect("writes");

    let loaded = UiSettings::load(&dir.0);

    assert!(loaded.reduce_motion);
    assert!(!loaded.developer_mode);
    assert_eq!(loaded.font_scale, 1.0);
    assert_eq!(loaded.locale, "en");
    assert_eq!(loaded.palette, "lunatrack");
}

#[test]
fn old_file_loads_with_empty_pane_sizes_and_advanced_items() {
    // Property: a file written before these fields existed still loads, and
    // every pane and item starts from its default.
    let dir = TempDir::new("old_file");
    std::fs::write(
        dir.0.join("ui_settings.json"),
        r#"{ "fontScale": 1.1, "locale": "en" }"#,
    )
    .expect("writes");

    let settings = UiSettings::load(&dir.0);

    assert!(settings.pane_sizes.is_empty());
    assert!(settings.advanced_items.is_empty());
    assert!(settings.collapsed_groups.is_empty());
}

#[test]
fn confirmed_safety_notice_loads_back_and_starts_unconfirmed() {
    // Property: a file from before the notice existed counts as not confirmed, so the
    // notice shows once, and a confirmed version survives a restart.
    let dir = TempDir::new("safety_notice");
    std::fs::write(dir.0.join("ui_settings.json"), r#"{ "locale": "ko" }"#).expect("writes");

    let old = UiSettings::load(&dir.0);
    assert_eq!(old.safety_notice, 0);

    let confirmed = UiSettings {
        safety_notice: 2,
        ..old
    };
    confirmed.save(&dir.0).expect("saves");

    assert_eq!(UiSettings::load(&dir.0), confirmed);
}

#[test]
fn update_checks_start_on_and_stay_off_once_turned_off() {
    // Property: a file from before the update check existed gets the check and its popup,
    // and each one the user turned off stays off after a restart.
    let dir = TempDir::new("update_checks");
    std::fs::write(dir.0.join("ui_settings.json"), r#"{ "locale": "ko" }"#).expect("writes");

    let old = UiSettings::load(&dir.0);
    assert!(old.check_updates);
    assert!(old.update_popup);

    let quiet = UiSettings {
        update_popup: false,
        ..old
    };
    quiet.save(&dir.0).expect("saves");
    assert_eq!(UiSettings::load(&dir.0), quiet);

    let off = UiSettings {
        check_updates: false,
        ..quiet
    };
    off.save(&dir.0).expect("saves");
    assert_eq!(UiSettings::load(&dir.0), off);
}

#[test]
fn pane_sizes_and_advanced_items_are_cleaned() {
    // Property: a size that cannot lay out a pane is dropped, and an item is
    // listed once, so the UI can toggle it by id.
    let settings = UiSettings {
        pane_sizes: [
            ("rail".to_owned(), 184.0),
            ("bad".to_owned(), -1.0),
            ("nan".to_owned(), f32::NAN),
        ]
        .into(),
        advanced_items: vec!["a".to_owned(), "b".to_owned(), "a".to_owned()],
        collapsed_groups: vec!["g".to_owned(), "g".to_owned()],
        ..UiSettings::default()
    }
    .normalized();

    assert_eq!(settings.pane_sizes.len(), 1);
    assert_eq!(settings.pane_sizes["rail"], 184.0);
    assert_eq!(settings.advanced_items, ["a", "b"]);
    assert_eq!(settings.collapsed_groups, ["g"]);
}

#[test]
fn tutorial_progress_loads_back_unchanged() {
    // Property: a tutorial left halfway goes on at the same step after a restart, with
    // what became of the steps before it.
    let dir = TempDir::new("tutorial");
    let settings = UiSettings {
        tutorial: "running".to_owned(),
        tutorial_step: "models".to_owned(),
        tutorial_marks: [
            ("capture".to_owned(), "done".to_owned()),
            ("cameras".to_owned(), "skipped".to_owned()),
        ]
        .into(),
        ..UiSettings::default()
    };

    settings.save(&dir.0).expect("saves");

    assert_eq!(UiSettings::load(&dir.0), settings);
}

#[test]
fn unknown_tutorial_values_are_dropped() {
    // Property: a state this version doesn't know counts as never started, and an
    // unknown mark is left out, while the rest of the file still loads.
    let dir = TempDir::new("tutorial_unknown");
    std::fs::write(
        dir.0.join("ui_settings.json"),
        r#"{ "fontScale": 1.1, "tutorial": "paused", "tutorialMarks": { "connect": "done", "capture": "later" } }"#,
    )
    .expect("writes");

    let settings = UiSettings::load(&dir.0);

    assert_eq!(settings.font_scale, 1.1);
    assert_eq!(settings.tutorial, "new");
    assert_eq!(settings.tutorial_marks.len(), 1);
    assert_eq!(settings.tutorial_marks["connect"], "done");
}

#[test]
fn advanced_snapshots_load_back_unchanged() {
    // Property: the UI's snapshot survives a restart as written, since the
    // backend does not know its shape.
    let dir = TempDir::new("snapshots");
    let snapshot = serde_json::json!({ "left": { "mode": "graph", "axes": {} } });
    let settings = UiSettings {
        advanced_snapshots: [("gaze".to_owned(), snapshot)].into(),
        ..UiSettings::default()
    };

    settings.save(&dir.0).expect("saves");

    assert_eq!(UiSettings::load(&dir.0), settings);
}
