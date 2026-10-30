//! The persisted calibration: engine-wide settings plus per-axis parameters.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::curve::{MonotoneCubic, Point, normalize_points_in, symmetrize_points};
use crate::filter::{FilterMode, FilterSettings, FilterTuning};
use crate::layout::{Domain, Layout};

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
}

/// Calibration of one item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemCalib {
    /// How strongly the two sides are blended toward their mean, 0 to 1.
    pub lr_sync: f32,

    /// Calibration per side id.
    pub sides: BTreeMap<String, SideCalib>,
}

impl ItemCalib {
    /// The item with every value forced into its valid range, without
    /// knowing its layout.
    pub fn normalized(mut self) -> Self {
        self.lr_sync = finite_or(self.lr_sync, 0.0).clamp(0.0, 1.0);

        for side in self.sides.values_mut() {
            for axis in side.axes.values_mut() {
                *axis = std::mem::take(axis).normalized();
            }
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
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            version: CALIBRATION_VERSION,
            global: Global::default(),
            items: BTreeMap::new(),
        }
    }
}

impl Calibration {
    /// Normalises everything without knowing the layout, so entries are only
    /// repaired (NaN, ordering), never dropped or domain-clamped.
    pub fn normalized(mut self) -> Self {
        self.global = self.global.normalized();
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
