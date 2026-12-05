//! UI settings persistence: defaults, normalization and the file format.

use std::path::PathBuf;

use lunatrack_lib::settings::{CameraView, UiSettings};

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
        reduce_motion: true,
        developer_mode: true,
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
fn camera_views_are_forced_into_range() {
    // Property: a hand-edited file cannot give the canvas an angle outside a
    // turn, a zoom that hides the picture or text that is not a color.
    let mut settings = UiSettings::default();
    settings.camera_views[1] = CameraView {
        rotation_deg: -90,
        zoom_percent: 9000,
        pad_color: "red; drop".to_owned(),
    };

    let view = &settings.normalized().camera_views[1];

    assert_eq!(view.rotation_deg, 270);
    assert_eq!(view.zoom_percent, 400);
    assert_eq!(view.pad_color, "#000000");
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
