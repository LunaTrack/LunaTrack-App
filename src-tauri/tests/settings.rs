//! UI settings persistence: defaults, normalization and the file format.

use std::path::PathBuf;

use facial_v2_pc_lib::settings::UiSettings;

/// Removes the temp directory when the test ends, also on a panic.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "facial_v2_pc_settings_{name}_{}",
            std::process::id()
        ));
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
    assert_eq!(loaded.font_scale, 1.0);
    assert_eq!(loaded.locale, "en");
}
