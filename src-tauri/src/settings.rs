//! Display preferences of the UI, kept in `ui_settings.json` in the state
//! directory.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracking::frames::FRAME_SIDE;

/// File name inside the state directory.
const FILE_NAME: &str = "ui_settings.json";

/// Suffix of the temporary file used for atomic saves.
const TEMP_SUFFIX: &str = ".tmp";

/// Allowed range of the UI font scale.
pub const FONT_SCALE_RANGE: (f32, f32) = (0.85, 1.3);

/// Languages the UI has messages for; the first is the fallback.
pub const SUPPORTED_LOCALES: [&str; 2] = ["en", "ko"];

/// Color palettes the UI has; the first is the fallback. Mirrors `src/lib/palettes.ts`.
pub const SUPPORTED_PALETTES: [&str; 6] = [
    "lunatrack",
    "catppuccin-mocha",
    "catppuccin-macchiato",
    "gruvbox-dark",
    "catppuccin-latte",
    "rose-pine-dawn",
];

/// Where the user is with the tutorial; the first is a user who never started it.
pub const TUTORIAL_STATES: [&str; 4] = ["new", "running", "skipped", "done"];

/// How a tutorial step the user left behind can have ended.
pub const TUTORIAL_MARKS: [&str; 2] = ["done", "skipped"];

/// Allowed width and height of a camera crop, in frame pixels. Past the frame's side
/// the crop reaches outside the frame and shows the picture smaller.
pub const CROP_SIDE_RANGE: (f32, f32) = (16.0, 448.0);

/// How far each camera's crop is turned at first. The cameras sit on their side in
/// the headset, so this shows the eyes and the mouth upright.
pub const DEFAULT_CROP_ANGLES: [f32; 3] = [90.0, -90.0, 90.0];

/// The part of one camera's frame that the Tracking page shows and the tracking
/// models read, in frame pixels. The device knows nothing of it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CameraCrop {
    /// Center of the rectangle, x right, 0 to the frame's side.
    pub center_x: f32,

    /// Center of the rectangle, y down, 0 to the frame's side.
    pub center_y: f32,

    /// Width of the rectangle before its turn, within [`CROP_SIDE_RANGE`].
    pub width: f32,

    /// Height of the rectangle before its turn, within [`CROP_SIDE_RANGE`].
    pub height: f32,

    /// Clockwise turn of the rectangle, -180 to 180 degrees.
    pub angle_deg: f32,
}

impl Default for CameraCrop {
    /// The whole frame, as it is.
    fn default() -> Self {
        let side = FRAME_SIDE as f32;

        Self {
            center_x: side / 2.0,
            center_y: side / 2.0,
            width: side,
            height: side,
            angle_deg: 0.0,
        }
    }
}

impl CameraCrop {
    /// The crop with every field forced into its valid range. A field that isn't a
    /// number (hand-edited file) takes its default.
    fn normalized(self) -> Self {
        let default = Self::default();
        let or_default =
            |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        let side = FRAME_SIDE as f32;

        let angle = or_default(self.angle_deg, default.angle_deg).rem_euclid(360.0);

        Self {
            center_x: or_default(self.center_x, default.center_x).clamp(0.0, side),
            center_y: or_default(self.center_y, default.center_y).clamp(0.0, side),
            width: or_default(self.width, default.width)
                .clamp(CROP_SIDE_RANGE.0, CROP_SIDE_RANGE.1),
            height: or_default(self.height, default.height)
                .clamp(CROP_SIDE_RANGE.0, CROP_SIDE_RANGE.1),
            angle_deg: if angle > 180.0 { angle - 360.0 } else { angle },
        }
    }

    /// The crop that shows what an old rotation and zoom showed: a centered square
    /// of side `FRAME_SIDE * 100 / zoom`, turned by `-rotation_deg`. The old view
    /// turned the picture clockwise, which is the rectangle turned counter-clockwise.
    fn from_legacy_view(rotation_deg: f64, zoom_percent: f64) -> Self {
        let rotation_deg = if rotation_deg.is_finite() {
            rotation_deg
        } else {
            0.0
        };
        let zoom_percent = if zoom_percent.is_finite() {
            zoom_percent
        } else {
            100.0
        };

        let side = FRAME_SIDE as f64 * 100.0 / zoom_percent.max(1.0);
        let center = FRAME_SIDE as f64 / 2.0;

        Self {
            center_x: center as f32,
            center_y: center as f32,
            width: side as f32,
            height: side as f32,
            angle_deg: (-rotation_deg) as f32,
        }
        .normalized()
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

    /// Color palette, one of [`SUPPORTED_PALETTES`].
    pub palette: String,

    /// Disables animations and transitions.
    pub reduce_motion: bool,

    /// Shows the tools and parameters meant for development.
    pub developer_mode: bool,

    /// Keeps what each VR gaze calibration and recenter measured as files, for
    /// comparing fits offline. Only counts in developer mode.
    pub save_gaze_runs: bool,

    /// The part of each camera's frame that the Tracking page shows and the models read.
    pub camera_crops: [CameraCrop; 3],

    /// Draws the points the eye model placed over the camera pictures.
    pub show_landmarks: bool,

    /// Remembered size of each resizable pane in pixels, by pane id.
    pub pane_sizes: BTreeMap<String, f32>,

    /// Calibration items whose Simple/Advanced switch was left on Advanced.
    pub advanced_items: Vec<String>,

    /// What Advanced held for each item now on Simple, by item id, for when it
    /// comes back. Its shape is the UI's own, so it is only stored here.
    pub advanced_snapshots: BTreeMap<String, serde_json::Value>,

    /// Groups of the calibration list that were left collapsed, by group id.
    pub collapsed_groups: Vec<String>,

    /// Where the user is with the tutorial, one of [`TUTORIAL_STATES`].
    pub tutorial: String,

    /// The tutorial step to show. The steps are the UI's own, so any id is kept.
    pub tutorial_step: String,

    /// How each tutorial step left behind ended, by step id: one of [`TUTORIAL_MARKS`].
    pub tutorial_marks: BTreeMap<String, String>,

    /// Version of the safety notice the user confirmed; 0 before the first time. The UI
    /// knows the current version and asks again when this one is older.
    pub safety_notice: u32,

    /// Asks GitHub for newer versions of the app, the firmware and LunaTrack-LEAP at the
    /// start and once a day.
    pub check_updates: bool,

    /// Shows a popup at the start when there is a newer version.
    pub update_popup: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            locale: SUPPORTED_LOCALES[0].to_owned(),
            palette: SUPPORTED_PALETTES[0].to_owned(),
            reduce_motion: false,
            developer_mode: false,
            save_gaze_runs: false,
            camera_crops: DEFAULT_CROP_ANGLES.map(|angle_deg| CameraCrop {
                angle_deg,
                ..CameraCrop::default()
            }),
            show_landmarks: true,
            pane_sizes: BTreeMap::new(),
            advanced_items: Vec::new(),
            advanced_snapshots: BTreeMap::new(),
            collapsed_groups: Vec::new(),
            tutorial: TUTORIAL_STATES[0].to_owned(),
            tutorial_step: String::new(),
            tutorial_marks: BTreeMap::new(),
            safety_notice: 0,
            check_updates: true,
            update_popup: true,
        }
    }
}

impl UiSettings {
    /// Whether the gaze runs are kept: the switch, and developer mode, which shows it.
    pub fn saves_gaze_runs(&self) -> bool {
        self.developer_mode && self.save_gaze_runs
    }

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

        if !SUPPORTED_PALETTES.contains(&self.palette.as_str()) {
            self.palette = Self::default().palette;
        }

        self.camera_crops = self.camera_crops.map(CameraCrop::normalized);

        // A bad size (hand-edited file) is dropped, so the pane takes its default.
        self.pane_sizes
            .retain(|_, size| size.is_finite() && *size >= 0.0);

        // The list is a set, and the UI toggles an item by id.
        let mut seen = BTreeSet::new();
        self.advanced_items.retain(|item| seen.insert(item.clone()));

        let mut seen = BTreeSet::new();
        self.collapsed_groups
            .retain(|group| seen.insert(group.clone()));

        if !TUTORIAL_STATES.contains(&self.tutorial.as_str()) {
            self.tutorial = Self::default().tutorial;
        }

        self.tutorial_marks
            .retain(|_, mark| TUTORIAL_MARKS.contains(&mark.as_str()));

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

        let parsed = serde_json::from_str::<serde_json::Value>(&text).and_then(|mut value| {
            migrate_camera_views(&mut value);

            serde_json::from_value::<Self>(value)
        });

        match parsed {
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

/// Turns the `cameraViews` of older versions into `cameraCrops`, so the framing the
/// user set up survives the update. Older versions kept a rotation and zoom per
/// camera; a missing element or field counts as no rotation and 100 percent zoom.
fn migrate_camera_views(value: &mut serde_json::Value) {
    let Some(object) = value.as_object_mut() else {
        return;
    };

    let Some(old) = object.remove("cameraViews") else {
        return;
    };

    if object.contains_key("cameraCrops") {
        return;
    }

    let views = old.as_array();
    let crops: Vec<CameraCrop> = (0..3)
        .map(|index| {
            let view = views.and_then(|views| views.get(index));
            let field = |name: &str, fallback: f64| {
                view.and_then(|view| view.get(name))
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(fallback)
            };

            CameraCrop::from_legacy_view(field("rotationDeg", 0.0), field("zoomPercent", 100.0))
        })
        .collect();

    if let Ok(crops) = serde_json::to_value(crops) {
        object.insert("cameraCrops".to_owned(), crops);
    }
}
