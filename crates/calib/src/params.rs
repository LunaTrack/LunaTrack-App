//! The persisted calibration: engine-wide settings plus per-axis parameters.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::curve::{MonotoneCubic, Point, normalize_points_in, symmetrize_points};
use crate::filter::{FilterMode, FilterSettings, FilterTuning};
use crate::gaze_fit::{GazeCheck, GazeFit};
use crate::layout::{Domain, Layout};
use crate::lid::LidByGaze;

/// Current format version of the persisted calibration.
pub const CALIBRATION_VERSION: u32 = 1;

/// Allowed engine rate in Hz.
pub const ENGINE_RATE_RANGE: (f32, f32) = (15.0, 240.0);

/// Allowed countdown of the recenter job in seconds.
pub const RECENTER_DELAY_RANGE: (f32, f32) = (1.0, 15.0);

/// Allowed length of an automatic calibration in seconds.
pub const AUTO_CALIBRATE_RANGE: (f32, f32) = (10.0, 120.0);

/// Smallest distance of a map range from 0 (signed) or between its ends (unit).
pub const MIN_RANGE_MAGNITUDE: f32 = 0.01;

/// Largest magnitude of a signed map range; centered values can exceed 1.
const SIGNED_RANGE_LIMIT: f32 = 2.0;

/// Replaces a non-finite value (hand-edited file) by `default`.
fn finite_or(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

/// Settings that apply to the whole engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Global {
    /// How often the engine evaluates the pipeline, in Hz.
    pub engine_rate_hz: f32,

    /// Filter used by axes whose mode is `inherit`; never `inherit` itself.
    pub filter_defaults: FilterSettings,

    /// Countdown of the recenter job, in seconds.
    pub recenter_delay_sec: f32,

    /// Length of an automatic calibration, in seconds.
    pub auto_calibrate_sec: f32,
}

impl Default for Global {
    fn default() -> Self {
        Self {
            engine_rate_hz: 60.0,
            filter_defaults: FilterSettings {
                mode: FilterMode::Smooth,
                tuning: FilterTuning::Strength { value: 0.5 },
            },
            recenter_delay_sec: 5.0,
            auto_calibrate_sec: 20.0,
        }
    }
}

impl Global {
    /// The settings with every field forced into its valid range.
    pub fn normalized(mut self) -> Self {
        let default = Self::default();

        self.engine_rate_hz = finite_or(self.engine_rate_hz, default.engine_rate_hz)
            .clamp(ENGINE_RATE_RANGE.0, ENGINE_RATE_RANGE.1);
        self.recenter_delay_sec = finite_or(self.recenter_delay_sec, default.recenter_delay_sec)
            .clamp(RECENTER_DELAY_RANGE.0, RECENTER_DELAY_RANGE.1);
        self.auto_calibrate_sec = finite_or(self.auto_calibrate_sec, default.auto_calibrate_sec)
            .clamp(AUTO_CALIBRATE_RANGE.0, AUTO_CALIBRATE_RANGE.1);

        // There is nothing left to inherit from at this level.
        self.filter_defaults = self.filter_defaults.normalized();
        if self.filter_defaults.mode == FilterMode::Inherit {
            self.filter_defaults.mode = default.filter_defaults.mode;
        }

        self
    }
}

/// How the centered value becomes the output value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MapMode {
    /// A linear map defined by a `[lo, hi]` range.
    #[default]
    Simple,

    /// A monotone curve through user-placed points.
    Graph,
}

/// Calibration of one axis of one side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AxisParams {
    /// Filter of this axis.
    pub filter: FilterSettings,

    /// Raw value that counts as the neutral position (centerable axes only).
    pub center: f32,

    /// Simple mode: centered `[lo, hi]` that maps to the whole output domain.
    pub range: [f32; 2],

    /// Graph mode: the curve points.
    pub curve: Vec<Point>,

    /// Output bounds `[lo, hi]`, applied in both modes.
    pub clamp: [f32; 2],

    /// Graph mode on a signed axis: keep the curve point-symmetric through
    /// the origin. Ignored on unit axes.
    pub symmetric: bool,
}

impl Default for AxisParams {
    fn default() -> Self {
        Self::default_for(Domain::Signed)
    }
}

impl AxisParams {
    /// The identity calibration for an axis of `domain`.
    pub fn default_for(domain: Domain) -> Self {
        let (lo, hi) = domain.range();

        Self {
            filter: FilterSettings::default(),
            center: 0.0,
            range: [lo, hi],
            curve: vec![Point::new(lo, lo), Point::new(hi, hi)],
            clamp: [lo, hi],
            // Gaze and jaw sideways move the same either way, so signed curves start mirrored.
            symmetric: domain == Domain::Signed,
        }
    }

    /// Forces every field into its valid range for an axis of `domain`.
    pub fn normalized_for(self, domain: Domain) -> Self {
        self.normalized_with(Some(domain))
    }

    /// Like [`Self::normalized_for`] for an axis the layout does not know:
    /// only NaN fixing, ordering and the widest sane bounds are applied.
    pub fn normalized(self) -> Self {
        self.normalized_with(None)
    }

    /// Shared body of both normalisations; `None` means unknown domain.
    fn normalized_with(mut self, domain: Option<Domain>) -> Self {
        let default = Self::default_for(domain.unwrap_or(Domain::Signed));
        let (dlo, dhi) = domain.unwrap_or(Domain::Signed).range();

        self.filter = self.filter.normalized();

        self.center = finite_or(self.center, 0.0).clamp(dlo, dhi);

        // Ends are ordered first so a swapped pair keeps its meaning.
        let mut lo = finite_or(self.range[0], default.range[0]);
        let mut hi = finite_or(self.range[1], default.range[1]);
        if lo > hi {
            std::mem::swap(&mut lo, &mut hi);
        }
        match domain {
            Some(Domain::Signed) => {
                // 0 must stay inside so the piecewise map keeps 0 at 0.
                lo = lo.clamp(-SIGNED_RANGE_LIMIT, -MIN_RANGE_MAGNITUDE);
                hi = hi.clamp(MIN_RANGE_MAGNITUDE, SIGNED_RANGE_LIMIT);
            }
            Some(Domain::Unit) => {
                // `max`/`min` instead of `clamp` because the bounds can cross
                // by rounding, which would panic.
                lo = lo.clamp(-1.0, 1.0 - MIN_RANGE_MAGNITUDE);
                hi = hi.max(lo + MIN_RANGE_MAGNITUDE).min(1.0);
            }
            None => {}
        }
        self.range = [lo, hi];

        self.curve = normalize_points_in(&self.curve, dlo, dhi);
        if self.symmetric && domain == Some(Domain::Signed) {
            self.curve = symmetrize_points(&self.curve);
        }

        let mut lo = finite_or(self.clamp[0], default.clamp[0]);
        let mut hi = finite_or(self.clamp[1], default.clamp[1]);
        if lo > hi {
            std::mem::swap(&mut lo, &mut hi);
        }
        if domain.is_some() {
            lo = lo.clamp(dlo, dhi);
            hi = hi.clamp(dlo, dhi);
        }
        self.clamp = [lo, hi];

        self
    }

    /// Simple-mode map of a centered value into the output domain.
    pub fn map_simple(&self, domain: Domain, centered: f32) -> f32 {
        let [lo, hi] = self.range;

        match domain {
            Domain::Unit => (centered - lo) / (hi - lo),
            // Two linear pieces keep 0 at 0 whatever the range is.
            Domain::Signed if centered >= 0.0 => centered / hi,
            Domain::Signed => centered / -lo,
        }
    }

    /// The centered value that the map, before the clamp, turns into `output`: where a
    /// recenter has to put the input for the output to read `output` there.
    ///
    /// A Graph curve needn't pass through 0, so centering on 0 alone isn't enough.
    /// An output the curve can't reach gives the nearest end; a flat stretch at
    /// `output` gives its middle.
    pub fn centered_for(&self, domain: Domain, mode: MapMode, output: f32) -> f32 {
        let [lo, hi] = self.range;

        match mode {
            MapMode::Simple => match domain {
                Domain::Unit => lo + output * (hi - lo),
                Domain::Signed if output >= 0.0 => output * hi,
                Domain::Signed => output * -lo,
            },
            MapMode::Graph => {
                let (Some(first), Some(last)) = (self.curve.first(), self.curve.last()) else {
                    return output;
                };
                let curve = MonotoneCubic::new(&self.curve);

                // The curve rises, so halving finds where it crosses `output`: from
                // the left with `below_too` off, from the right with it on.
                let crossing = |below_too: bool| {
                    let (mut left, mut right) = (first.x, last.x);

                    for _ in 0..40 {
                        let middle = (left + right) / 2.0;
                        let value = curve.eval(middle);

                        if value < output || (below_too && value == output) {
                            left = middle;
                        } else {
                            right = middle;
                        }
                    }

                    (left + right) / 2.0
                };

                (crossing(false) + crossing(true)) / 2.0
            }
        }
    }

    /// Clamps a mapped value to the output bounds.
    pub fn clamp_output(&self, mapped: f32) -> f32 {
        mapped.clamp(self.clamp[0], self.clamp[1])
    }

    /// Map and clamp of a centered value in the given `mode`.
    ///
    /// Builds the curve on every call in graph mode; the engine caches it.
    pub fn evaluate(&self, domain: Domain, mode: MapMode, centered: f32) -> f32 {
        let mapped = match mode {
            MapMode::Simple => self.map_simple(domain, centered),
            MapMode::Graph => MonotoneCubic::new(&self.curve).eval(centered),
        };

        self.clamp_output(mapped)
    }
}

/// Calibration of one side of an item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SideCalib {
    /// Map mode of this side.
    pub mode: MapMode,

    /// Parameters per axis id.
    pub axes: BTreeMap<String, AxisParams>,

    /// On a gaze side: how that eye's lid open level changes with its gaze, learned by
    /// the look-around. It lives with the gaze because it is in the gaze's units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lid_by_gaze: Option<LidByGaze>,

    /// On a gaze side: the 2D correction of the raw gaze the VR dot calibration
    /// learned. It runs before the center and the map.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaze_fit: Option<GazeFit>,

    /// On a gaze side: how far the gaze landed from the check dots after the last
    /// VR calibration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaze_check: Option<GazeCheck>,

    /// On an eyelid side: the raw lid of an eye held wide, from the eyelid job, where
    /// the widen is full. Without it the widen is full at [`FALLBACK_WIDE_RATIO`] times
    /// the open level.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide: Option<f32>,

    /// On an eyelid side: the raw lid a relaxed open eye reached (the open window's
    /// 95th percentile) in the eyelid job. The widen never starts below it, whatever
    /// the dead zone, so a person's own lid noise doesn't read as widen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_ceiling: Option<f32>,
}

/// Allowed range of the max divergence value, in the item's own units.
pub const MAX_DIVERGENCE_RANGE: (f32, f32) = (0.05, 2.0);

/// Allowed range of each divergence clamp limit, in gaze units.
pub const DIVERGENCE_LIMIT_RANGE: (f32, f32) = (0.0, 2.0);

/// Which eye the `dominant` gaze mode follows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EyeSide {
    #[default]
    Left,
    Right,
}

/// How the two gaze points are combined.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GazeMode {
    /// Each eye follows its own gaze.
    #[default]
    Independent,

    /// Both eyes get the mean of the two gazes.
    Fused,

    /// Both eyes follow the eye named by `dominantEye`.
    Dominant,
}

/// Limits on how far the eyes may point away from or toward each other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DivergenceClamp {
    /// Whether the limits apply. They have no effect outside independent mode.
    pub enabled: bool,

    /// How far the eyes may turn in toward each other, in x.
    pub max_converge_x: f32,

    /// Largest vertical difference between the eyes.
    pub max_gap_y: f32,
}

impl Default for DivergenceClamp {
    fn default() -> Self {
        Self {
            enabled: true,
            max_converge_x: 0.1,
            max_gap_y: 0.1,
        }
    }
}

impl DivergenceClamp {
    /// The limits with every value forced into range.
    pub fn normalized(self) -> Self {
        let default = Self::default();
        let (lo, hi) = DIVERGENCE_LIMIT_RANGE;

        Self {
            enabled: self.enabled,
            max_converge_x: finite_or(self.max_converge_x, default.max_converge_x).clamp(lo, hi),
            max_gap_y: finite_or(self.max_gap_y, default.max_gap_y).clamp(lo, hi),
        }
    }
}

/// Allowed range of the gaze full scale, in degrees.
pub const GAZE_FULL_SCALE_RANGE: (f32, f32) = (10.0, 60.0);

/// Allowed range of the widen dead zone, as a share of the open-to-wide span.
pub const WIDEN_DEAD_ZONE_RANGE: (f32, f32) = (0.0, 0.8);

/// Smallest wide level, as a multiple of the open level, that counts as measured. A
/// stored one below it is ignored for the fallback: it would leave a widen span of a
/// percent or so of the lid, which noise fills (seen live at 1.01).
pub const MIN_WIDE_RATIO: f32 = 1.05;

/// Where the widen is full without a measured wide level: this many times the open
/// level. Babble Frame Runtime starts at 1.15, and LEAP measured about 1.14.
pub const FALLBACK_WIDE_RATIO: f32 = 1.15;

/// Settings of the eye post stage, which act on the gaze and lid outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EyeSettings {
    /// How the two gazes are combined.
    pub gaze_mode: GazeMode,

    /// The eye that `dominant` follows.
    pub dominant_eye: EyeSide,

    /// Limits on the eyes' divergence. Only used in independent mode.
    pub divergence_clamp: DivergenceClamp,

    /// How many degrees a gaze output of ±1 stands for. The VR calibration aims
    /// its dots with it.
    pub gaze_full_scale_deg: f32,

    /// Whether the eyelids' widen is worked out and sent. Off by default until it is
    /// detected in a more reliable way.
    pub widen: bool,

    /// Share of the open-to-wide span that gives no widen yet, so an open eye's small
    /// moves don't flicker the widen.
    pub widen_dead_zone: f32,
}

impl Default for EyeSettings {
    fn default() -> Self {
        Self {
            gaze_mode: GazeMode::default(),
            dominant_eye: EyeSide::default(),
            divergence_clamp: DivergenceClamp::default(),
            gaze_full_scale_deg: 30.0,
            widen: false,
            widen_dead_zone: 0.25,
        }
    }
}

impl EyeSettings {
    /// The settings with every value forced into range.
    pub fn normalized(mut self) -> Self {
        let (lo, hi) = GAZE_FULL_SCALE_RANGE;

        self.divergence_clamp = self.divergence_clamp.normalized();
        self.gaze_full_scale_deg = finite_or(
            self.gaze_full_scale_deg,
            Self::default().gaze_full_scale_deg,
        )
        .clamp(lo, hi);

        let (lo, hi) = WIDEN_DEAD_ZONE_RANGE;
        self.widen_dead_zone =
            finite_or(self.widen_dead_zone, Self::default().widen_dead_zone).clamp(lo, hi);

        self
    }
}

/// Stops the two sides of an item from being blended when they differ too much,
/// so a wink or a one-sided expression gets through.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MaxDivergence {
    /// Off by default, so existing calibrations behave as before.
    pub enabled: bool,

    /// Difference between the sides at which the blend starts to let go.
    pub value: f32,
}

impl Default for MaxDivergence {
    fn default() -> Self {
        Self {
            enabled: false,
            value: 0.3,
        }
    }
}

impl MaxDivergence {
    /// The setting with its value forced into range.
    pub fn normalized(self) -> Self {
        let default = Self::default();
        let (lo, hi) = MAX_DIVERGENCE_RANGE;

        Self {
            enabled: self.enabled,
            value: finite_or(self.value, default.value).clamp(lo, hi),
        }
    }
}

/// Calibration of one item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemCalib {
    /// How strongly the two sides are blended toward their mean, 0 to 1.
    pub lr_sync: f32,

    /// When the two sides differ by more than this, the blend lets go.
    pub max_divergence: MaxDivergence,

    /// Calibration per side id.
    pub sides: BTreeMap<String, SideCalib>,
}

impl ItemCalib {
    /// The item with every value forced into its valid range, without
    /// knowing its layout.
    pub fn normalized(mut self) -> Self {
        self.lr_sync = finite_or(self.lr_sync, 0.0).clamp(0.0, 1.0);
        self.max_divergence = self.max_divergence.normalized();

        for side in self.sides.values_mut() {
            for axis in side.axes.values_mut() {
                *axis = std::mem::take(axis).normalized();
            }
            side.lid_by_gaze = side.lid_by_gaze.map(LidByGaze::normalized);
            side.gaze_fit = side.gaze_fit.and_then(GazeFit::normalized);
            side.gaze_check = side.gaze_check.take().and_then(GazeCheck::normalized);
            side.wide = side.wide.filter(|wide| wide.is_finite());
            side.open_ceiling = side.open_ceiling.filter(|ceiling| ceiling.is_finite());
        }

        self
    }
}

/// The whole persisted calibration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Calibration {
    /// Format version of this file.
    pub version: u32,

    /// Engine-wide settings.
    pub global: Global,

    /// Calibration per item id.
    pub items: BTreeMap<String, ItemCalib>,

    /// Settings of the eye post stage.
    pub eye: EyeSettings,
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            version: CALIBRATION_VERSION,
            global: Global::default(),
            items: BTreeMap::new(),
            eye: EyeSettings::default(),
        }
    }
}

impl Calibration {
    /// Normalises everything without knowing the layout, so entries are only
    /// repaired (NaN, ordering), never dropped or domain-clamped.
    pub fn normalized(mut self) -> Self {
        self.global = self.global.normalized();
        self.eye = self.eye.normalized();
        self.items = self
            .items
            .into_iter()
            .map(|(id, item)| (id, item.normalized()))
            .collect();

        self
    }

    /// Makes the calibration complete and valid for `layout`.
    ///
    /// Missing items, sides and axes get defaults and everything the layout
    /// knows is normalised for its domain. Entries the layout does not
    /// mention are kept (only repaired), so editing the layout never destroys
    /// saved data.
    pub fn resolve(self, layout: &Layout) -> Self {
        let mut calibration = self.normalized();

        for item in layout.items() {
            let item_calib = calibration.items.entry(item.id.clone()).or_default();

            for side in &item.sides {
                let side_calib = item_calib.sides.entry(side.id.clone()).or_default();

                for axis in &item.axes {
                    // A derived axis runs on its source's calibration and has none.
                    if axis.derived {
                        side_calib.axes.remove(&axis.id);
                        continue;
                    }

                    let params = side_calib
                        .axes
                        .entry(axis.id.clone())
                        .or_insert_with(|| AxisParams::default_for(axis.domain));

                    *params = std::mem::take(params).normalized_for(axis.domain);
                }
            }
        }

        calibration
    }
}
