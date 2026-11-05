//! Display preferences of the UI, kept in `ui_settings.json` in the state
//! directory.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name inside the state directory.
const FILE_NAME: &str = "ui_settings.json";

/// Suffix of the temporary file used for atomic saves.
const TEMP_SUFFIX: &str = ".tmp";

/// Allowed range of the UI font scale.
pub const FONT_SCALE_RANGE: (f32, f32) = (0.85, 1.3);

/// Languages the UI has messages for; the first is the fallback.
pub const SUPPORTED_LOCALES: [&str; 2] = ["en", "ko"];

/// Allowed zoom of a camera view, in percent.
pub const VIEW_ZOOM_RANGE: (i32, i32) = (25, 400);

/// How one camera is shown on this PC. The device knows nothing of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CameraView {
    /// Clockwise rotation, 0 to 359 degrees.
    pub rotation_deg: i32,

    /// 100 shows one frame pixel per canvas pixel.
    pub zoom_percent: i32,

    /// Fills what the turned or shrunk frame leaves empty, as `#rrggbb`.
    pub pad_color: String,
}

impl Default for CameraView {
    fn default() -> Self {
        Self {
            rotation_deg: 0,
            zoom_percent: 100,
            pad_color: "#000000".to_owned(),
        }
    }
}

impl CameraView {
    /// The view with every field forced into its valid range.
    fn normalized(mut self) -> Self {
        self.rotation_deg = self.rotation_deg.rem_euclid(360);
        self.zoom_percent = self
            .zoom_percent
            .clamp(VIEW_ZOOM_RANGE.0, VIEW_ZOOM_RANGE.1);

        let is_color = self.pad_color.len() == 7
            && self.pad_color.starts_with('#')
            && self.pad_color[1..].bytes().all(|b| b.is_ascii_hexdigit());
        if !is_color {
            self.pad_color = Self::default().pad_color;
        }

        self
    }
}

/// What the user can change about how the UI looks.
///
/// Missing fields take their defaults and unknown fields are ignored, so files
/// written by older or newer versions still load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiSettings {
    /// Multiplier of the base font size.
    pub font_scale: f32,

    /// Language tag, one of [`SUPPORTED_LOCALES`].
    pub locale: String,

    /// Disables animations and transitions.
    pub reduce_motion: bool,

    /// Shows the tools and parameters meant for development.
    pub developer_mode: bool,

    /// How each camera is shown.
    pub camera_views: [CameraView; 3],

    /// Remembered size of each resizable pane in pixels, by pane id.
    pub pane_sizes: BTreeMap<String, f32>,

    /// Calibration items whose Simple/Advanced switch was left on Advanced.
    pub advanced_items: Vec<String>,

    /// What Advanced held for each item now on Simple, by item id, for when it
    /// comes back. Its shape is the UI's own, so it is only stored here.
    pub advanced_snapshots: BTreeMap<String, serde_json::Value>,

    /// Groups of the calibration list that were left collapsed, by group id.
    pub collapsed_groups: Vec<String>,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            locale: SUPPORTED_LOCALES[0].to_owned(),
            reduce_motion: false,
            developer_mode: false,
            camera_views: Default::default(),
            pane_sizes: BTreeMap::new(),
            advanced_items: Vec::new(),
            advanced_snapshots: BTreeMap::new(),
            collapsed_groups: Vec::new(),
        }
    }
}

impl UiSettings {
    /// The settings with every field forced into its valid range.
    pub fn normalized(mut self) -> Self {
        // A NaN scale (hand-edited file) would survive `clamp`, so it resets.
        self.font_scale = if self.font_scale.is_finite() {
            self.font_scale
                .clamp(FONT_SCALE_RANGE.0, FONT_SCALE_RANGE.1)
        } else {
            Self::default().font_scale
        };

        if !SUPPORTED_LOCALES.contains(&self.locale.as_str()) {
            self.locale = Self::default().locale;
        }

        self.camera_views = self.camera_views.map(CameraView::normalized);

        // A bad size (hand-edited file) is dropped, so the pane takes its default.
        self.pane_sizes
            .retain(|_, size| size.is_finite() && *size >= 0.0);

        // The list is a set, and the UI toggles an item by id.
        let mut seen = BTreeSet::new();
        self.advanced_items.retain(|item| seen.insert(item.clone()));

        let mut seen = BTreeSet::new();
        self.collapsed_groups
            .retain(|group| seen.insert(group.clone()));

        self
    }

    /// Loads the settings from `dir`. A missing or unreadable file gives the
    /// defaults: preferences must never keep the app from starting.
    pub fn load(dir: &Path) -> Self {
        let path = file_path(dir);

        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "ui settings unreadable, using defaults");

                return Self::default();
            }
        };

        match serde_json::from_str::<Self>(&text) {
            Ok(settings) => settings.normalized(),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "ui settings corrupt, using defaults");

                Self::default()
            }
        }
    }

    /// Writes the settings atomically: temporary file, then rename, so a crash
    /// never leaves a half-written file.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let path = file_path(dir);
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;

        fs::create_dir_all(dir)?;

        let mut temp = path.clone().into_os_string();
        temp.push(TEMP_SUFFIX);
        let temp = PathBuf::from(temp);

        let written = fs::write(&temp, text).and_then(|()| fs::rename(&temp, &path));
        if written.is_err() {
            // Do not leave the temporary file behind.
            let _ = fs::remove_file(&temp);
        }

        written
    }
}

/// Location of the settings file inside `dir`.
fn file_path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}
