//! Modular per-axis filters.
//!
//! A filter receives raw samples at the input rate ([`AxisFilter::ingest`])
//! and is evaluated at the engine rate ([`AxisFilter::output`]); the two rates
//! are independent. Adding a filter (e.g. a Kalman filter) takes one new
//! [`FilterMode`] variant, one arm in [`param_specs`] and one in [`build`].

mod hold;
mod one_euro;
mod predict;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use hold::Hold;
pub use one_euro::OneEuro;
pub use predict::Predict;

/// A filter for one axis.
pub trait AxisFilter: Send {
    /// Records a raw sample `x` that arrived at time `t` (seconds).
    fn ingest(&mut self, x: f32, t: f64);

    /// The filtered value at time `t` (seconds, not before the last call).
    fn output(&mut self, t: f64) -> f32;

    /// Forgets all state, as if freshly built.
    fn reset(&mut self);
}

/// Which filter an axis uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilterMode {
    /// Use the global default (only valid on axes, never on the default).
    Inherit,

    /// No filtering: the last raw sample is held.
    None,

    /// One Euro smoothing.
    Smooth,

    /// One Euro smoothing plus a velocity based lead.
    Predict,
}

/// How the filter parameters are chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FilterTuning {
    /// One slider from 0 (light) to 1 (heavy) that maps to all parameters.
    Strength {
        /// Slider position in `[0, 1]`.
        value: f32,
    },

    /// Every parameter set by hand, keyed by [`ParamSpec::id`].
    Custom {
        /// Parameter values; missing ones take their default.
        params: BTreeMap<String, f32>,

        /// The strength the user tuned from, kept so the slider can still
        /// show it and "Simple mode" can return to it.
        #[serde(default)]
        strength: Option<f32>,
    },
}

/// Filter choice and tuning of one axis (or the global default).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilterSettings {
    /// Which filter to use.
    pub mode: FilterMode,

    /// How its parameters are chosen.
    pub tuning: FilterTuning,
}

impl Default for FilterSettings {
    fn default() -> Self {
        Self {
            mode: FilterMode::Inherit,
            tuning: FilterTuning::Strength { value: 0.5 },
        }
    }
}

impl FilterSettings {
    /// The settings with every value forced into its valid range.
    pub fn normalized(mut self) -> Self {
        self.tuning = match self.tuning {
            FilterTuning::Strength { value } => FilterTuning::Strength {
                // A NaN would survive `clamp`, so it resets to the middle.
                value: if value.is_finite() {
                    value.clamp(0.0, 1.0)
                } else {
                    0.5
                },
            },
            FilterTuning::Custom { params, strength } => {
                // Predict's specs are a superset of Smooth's.
                let specs = param_specs(FilterMode::Predict);
                let params = params
                    .into_iter()
                    .filter(|(_, v)| v.is_finite())
                    .map(|(id, v)| {
                        let v = match specs.iter().find(|s| s.id == id) {
                            Some(spec) => v.clamp(spec.min, spec.max),
                            None => v,
                        };

                        (id, v)
                    })
                    .collect();

                // A broken remembered strength is dropped, not repaired: it is only a hint.
                let strength = strength
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(0.0, 1.0));

                FilterTuning::Custom { params, strength }
            }
        };

        self
    }
}

/// Description of one tunable parameter, for building the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    /// Key in [`FilterTuning::Custom`].
    pub id: String,

    /// i18n key of the display name.
    pub label_key: String,

    /// Short unit text such as `Hz` or `ms`; empty if unitless.
    pub unit: String,

    /// Smallest allowed value.
    pub min: f32,

    /// Largest allowed value.
    pub max: f32,

    /// Suggested slider step.
    pub step: f32,

    /// Value used when a custom tuning omits the parameter.
    #[serde(rename = "default")]
    pub default_value: f32,
}

/// Parameter values at strength `s`, for every parameter of every mode.
///
/// The filter runs on output values (gaze in ±1, lids in 0..1), so speeds are
/// in output units per second: a saccade or a blink moves at about 10 to 20.
/// `fast` is the eyelid curve, which lets a blink through sooner. The values
/// are estimates until they are tuned on recordings.
fn strength_params(s: f32, fast: bool) -> BTreeMap<String, f32> {
    // Log-spaced cutoff: 10 Hz (barely smoothed) down to 0.3 Hz (heavy).
    let min_cutoff = 10.0 * (0.3_f32 / 10.0).powf(s);

    // Heavier smoothing relies a little less on speed adaptation. At strength
    // 0.5 a move of 10 per second raises the cutoff by about 6 Hz.
    let beta = 1.0 * (1.0 - 0.7 * s);

    // The lid's speed estimate reacts sooner, and its speed counts double.
    let (beta, d_cutoff) = if fast { (2.0 * beta, 3.0) } else { (beta, 1.0) };

    BTreeMap::from([
        ("minCutoff".to_owned(), min_cutoff),
        ("beta".to_owned(), beta),
        ("dCutoff".to_owned(), d_cutoff),
        ("leadMs".to_owned(), s * 50.0),
        ("maxStep".to_owned(), 0.15),
    ])
}

/// The tunable parameters of `mode`; empty for modes without any.
pub fn param_specs(mode: FilterMode) -> Vec<ParamSpec> {
    let defaults = strength_params(0.5, false);
    let spec = |id: &str, label_key: &str, unit: &str, min: f32, max: f32, step: f32| ParamSpec {
        id: id.to_owned(),
        label_key: label_key.to_owned(),
        unit: unit.to_owned(),
        min,
        max,
        step,
        default_value: defaults[id],
    };

    let smooth = [
        spec(
            "minCutoff",
            "filter_param_min_cutoff",
            "Hz",
            0.05,
            20.0,
            0.05,
        ),
        spec("beta", "filter_param_beta", "", 0.0, 4.0, 0.01),
        spec("dCutoff", "filter_param_d_cutoff", "Hz", 0.1, 10.0, 0.1),
    ];

    match mode {
        FilterMode::Inherit | FilterMode::None => Vec::new(),
        FilterMode::Smooth => smooth.into(),
        FilterMode::Predict => {
            let mut specs: Vec<ParamSpec> = smooth.into();

            specs.push(spec(
                "leadMs",
                "filter_param_lead_ms",
                "ms",
                0.0,
                100.0,
                1.0,
            ));
            specs.push(spec("maxStep", "filter_param_max_step", "", 0.0, 1.0, 0.01));
            specs
        }
    }
}

/// The concrete parameter values of `mode` under `tuning`.
///
/// Strength tunings map along a fixed curve (the eyelid one when `fast`);
/// custom values are clamped to their specs and missing ones fall back to the
/// strength 0.5 defaults.
pub fn resolve_params(
    mode: FilterMode,
    tuning: &FilterTuning,
    fast: bool,
) -> BTreeMap<String, f32> {
    let specs = param_specs(mode);

    match tuning {
        FilterTuning::Strength { value } => {
            let s = if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.5
            };
            let mut params = strength_params(s, fast);

            // Only the parameters the mode actually has.
            params.retain(|id, _| specs.iter().any(|spec| &spec.id == id));
            params
        }
        FilterTuning::Custom { params, .. } => specs
            .iter()
            .map(|spec| {
                let v = params
                    .get(&spec.id)
                    .copied()
                    .filter(|v| v.is_finite())
                    .unwrap_or(spec.default_value);

                (spec.id.clone(), v.clamp(spec.min, spec.max))
            })
            .collect(),
    }
}

/// Builds the filter for `mode` and `tuning`, on the eyelid curve when `fast`.
///
/// [`FilterMode::Inherit`] must be resolved to a concrete mode by the caller
/// (the engine uses the global default); it is treated like
/// [`FilterMode::None`] here to stay total.
pub fn build(mode: FilterMode, tuning: &FilterTuning, fast: bool) -> Box<dyn AxisFilter> {
    let p = resolve_params(mode, tuning, fast);

    match mode {
        FilterMode::Inherit | FilterMode::None => Box::new(Hold::default()),
        FilterMode::Smooth => Box::new(OneEuro::new(p["minCutoff"], p["beta"], p["dCutoff"])),
        FilterMode::Predict => Box::new(Predict::new(
            OneEuro::new(p["minCutoff"], p["beta"], p["dCutoff"]),
            p["leadMs"],
            p["maxStep"],
        )),
    }
}
