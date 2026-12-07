//! A record of one VR gaze calibration: what each dot and check dot measured, per
//! eye, and the fit the run left.
//!
//! The calibration itself keeps only the fit. To compare other fits offline on the
//! same eyes, the raw medians behind it have to be kept too, and the check dots,
//! which the fit never saw, are the fairest test of one. The caller saves the record;
//! nothing here reads it back.

use serde::{Deserialize, Serialize};

use crate::curve::Point;
use crate::gaze_fit::GazeFit;

/// Format version of [`GazeRun`]. Raise it when a field changes meaning.
pub const GAZE_RUN_VERSION: u32 = 1;

/// One run: a dot fit, a check, all of one auto calibration, or a precise or
/// fast recenter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GazeRun {
    pub version: u32,

    /// Degrees per output unit; targets and medians are in output units.
    pub full_scale_deg: f32,

    /// What the caller knew when the run started.
    pub context: RunContext,

    /// One entry per eye that sent samples.
    pub eyes: Vec<EyeRun>,
}

impl Default for GazeRun {
    fn default() -> Self {
        Self {
            version: GAZE_RUN_VERSION,
            full_scale_deg: 30.0,
            context: RunContext::default(),
            eyes: Vec::new(),
        }
    }
}

impl GazeRun {
    /// Adds what a later step of the same run measured: its dots or check dots,
    /// and the fit it ended with. The earlier step's lists stay where the later
    /// one has none.
    pub fn merge(&mut self, later: GazeRun) {
        self.full_scale_deg = later.full_scale_deg;

        for eye in later.eyes {
            match self.eyes.iter_mut().find(|known| known.side == eye.side) {
                Some(known) => {
                    if !eye.dots.is_empty() {
                        known.dots = eye.dots;
                    }
                    if !eye.check.is_empty() {
                        known.check = eye.check;
                    }
                    if !eye.recenter.is_empty() {
                        known.recenter = eye.recenter;
                    }
                    if !eye.fast_recenter.is_empty() {
                        known.fast_recenter = eye.fast_recenter;
                    }
                    known.fit = eye.fit.or(known.fit);
                    known.curves = eye.curves.or(known.curves.take());
                    known.center = eye.center;
                }
                None => self.eyes.push(eye),
            }
        }
    }
}

/// What the caller knew when the run started.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunContext {
    /// When the run started, in milliseconds since the Unix epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_unix_ms: Option<u64>,

    /// The eye model that made the raw gaze, as the tracking settings name it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,

    /// Where SteamVR put the left and right eye in head space, in meters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eye_positions: Option<[[f32; 3]; 2]>,
}

/// One eye of a run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EyeRun {
    pub side: String,

    /// The fit's dots, in the order they were shown.
    pub dots: Vec<DotRecord>,

    /// The check's dots, in the order they were shown.
    pub check: Vec<DotRecord>,

    /// A precise recenter's dots, in the order they were shown.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recenter: Vec<DotRecord>,

    /// A one-dot recenter's dot straight ahead: Fast recenter, or an Auto
    /// calibrate's first step.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fast_recenter: Vec<DotRecord>,

    /// Stage A and the curves (x, y) the run left, and the centers under them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<GazeFit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curves: Option<[Vec<Point>; 2]>,
    pub center: [f32; 2],
}

/// What one eye gave at one dot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DotRecord {
    /// Where the eye had to look, in output units.
    pub target: [f32; 2],

    /// The median raw gaze the fit or check used; `None` when too few samples were
    /// left after the blinks and outliers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<[f32; 2]>,

    /// The interquartile range of the open-eye raw gaze per axis: how still the eye
    /// held, and how noisy the model was.
    pub iqr: [f32; 2],

    /// Samples in the capture window, and how many were kept after the blinks and
    /// outliers.
    pub samples: u32,
    pub kept: u32,

    /// The median raw lid of the kept samples, when the lid was live.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lid: Option<f32>,
}
