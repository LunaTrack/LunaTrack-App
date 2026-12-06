//! The calibration engine: raw samples in, calibrated values out.
//!
//! Per axis: raw -> (gaze correction) -> minus center -> map -> filter -> clamp,
//! then the two sides of an item may be blended. The gaze correction is the 2D
//! one a VR dot calibration learns (see [`crate::gaze_fit`]); it needs both gaze
//! axes of an eye, so it runs on the frame before the axes split up. Raw samples arrive through [`Engine::ingest`]
//! at the input rate and are mapped there, so the filter sees each sample at the
//! time it arrived, in output units; [`Engine::tick`] evaluates everything at the
//! engine rate.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::curve::{MonotoneCubic, Point};
use crate::eye::{EyeFrame, EyeSlots, EyeStage, smoothstep};
use crate::filter::{AxisFilter, FilterMode, FilterSettings, build};
use crate::layout::{DERIVED_WIDEN, Domain, Layout};
use crate::lid;
use crate::params::{
    AxisParams, Calibration, FALLBACK_WIDE_RATIO, Global, MIN_WIDE_RATIO, MapMode, MaxDivergence,
};

/// The item the eye post stage reads its gaze from. It never gets left/right sync,
/// because the stage already blends the two eyes in a way sync would undo.
pub(crate) const GAZE_ITEM: &str = "gaze";

/// The item of the eyelids.
pub(crate) const EYELID_ITEM: &str = "eyelid";

/// The eye sides, in the order of [`EyeSlots`].
pub(crate) const EYE_SIDES: [&str; 2] = ["left", "right"];

/// A lid at least this open lets its eye's gaze update the gaze the lid stage holds.
const LID_OPEN_ENOUGH: f32 = 0.6;

/// How far each new gaze sample moves the held gaze, 0 to 1.
const HELD_GAZE_STEP: f32 = 0.3;

/// The widen's span moves up by this share of the open level per unit of held gaze
/// past [`WIDEN_MARGIN_FROM`]. The lid model misses more away from the middle: a
/// relaxed lid read up to 1.05 times its predicted open level straight ahead, but 1.11
/// to 1.13 at gaze 0.5 to 1.25 (LEAP, 2026-12-06), which read as widen in the corners.
const WIDEN_MARGIN_PER_GAZE: f32 = 0.08;

/// Gaze distance from the middle up to which the widen needs no extra margin.
const WIDEN_MARGIN_FROM: f32 = 0.25;

/// Narrowest widen span, as a share of the open level, when the relaxed ceiling
/// pushes its start up to the wide level.
const MIN_WIDEN_SPAN: f32 = 0.03;

/// How long a left/right weight takes to rise back to 1, in seconds. A drop is at
/// once, so a wink isn't delayed. The rise keeps the weight from flickering at the edge.
const WEIGHT_RISE_SEC: f64 = 0.2;

/// Address of one calibrated value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AxisKey {
    /// Item id.
    pub item: String,

    /// Side id.
    pub side: String,

    /// Axis id.
    pub axis: String,
}

impl AxisKey {
    /// Shorthand constructor.
    pub fn new(item: &str, side: &str, axis: &str) -> Self {
        Self {
            item: item.to_owned(),
            side: side.to_owned(),
            axis: axis.to_owned(),
        }
    }
}

/// One set of raw samples, as produced by a source or the device.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawFrame {
    values: BTreeMap<AxisKey, f32>,
}

impl RawFrame {
    /// An empty frame.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets (or replaces) the sample of one axis.
    pub fn set(&mut self, item: &str, side: &str, axis: &str, value: f32) {
        self.values.insert(AxisKey::new(item, side, axis), value);
    }

    /// The sample of `key`, if present.
    pub fn get(&self, key: &AxisKey) -> Option<f32> {
        self.values.get(key).copied()
    }

    /// All samples ordered by key.
    pub fn iter(&self) -> impl Iterator<Item = (&AxisKey, f32)> {
        self.values.iter().map(|(key, value)| (key, *value))
    }

    /// Number of samples.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the frame holds no sample.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// Every stage of the pipeline for one axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisOutput {
    /// The newest raw sample.
    pub raw: f32,

    /// After the gaze correction; equals `raw` on every other axis and on a gaze
    /// without one. Centers are measured on this.
    #[serde(default)]
    pub corrected: f32,

    /// After subtracting the center (equals `raw` if not centerable).
    pub centered: f32,

    /// After the map (sensitivity range or curve), before the filter. The
    /// graph editor marks this on its curve.
    pub mapped: f32,

    /// After the filter, before the blend and the clamp.
    pub value: f32,

    /// After the left/right blend and then the clamp; this is what drives the
    /// avatar. The clamp comes last so nothing, the blend included, can push
    /// the output out of its bounds.
    #[serde(rename = "final")]
    pub final_value: f32,

    /// Whether the source provides this axis right now. An inactive axis holds
    /// old or never-fed values, so nothing may act on them.
    #[serde(default = "active_default")]
    pub active: bool,
}

/// An axis counts as provided unless a source says otherwise.
fn active_default() -> bool {
    true
}

impl Default for AxisOutput {
    fn default() -> Self {
        Self {
            raw: 0.0,
            corrected: 0.0,
            centered: 0.0,
            mapped: 0.0,
            value: 0.0,
            final_value: 0.0,
            active: active_default(),
        }
    }
}

/// The result of one [`Engine::tick`], addressable by key or by item.
#[derive(Debug, Clone)]
pub struct Outputs {
    keys: Arc<[AxisKey]>,
    index: Arc<HashMap<AxisKey, usize>>,
    items: Arc<HashMap<String, Range<usize>>>,
    values: Vec<AxisOutput>,
}

impl Outputs {
    /// Builds outputs from loose entries. Entries of one item must be
    /// adjacent for [`Self::item`] to find them.
    pub fn from_entries(entries: Vec<(AxisKey, AxisOutput)>) -> Self {
        let mut index = HashMap::new();
        let mut items: HashMap<String, Range<usize>> = HashMap::new();

        for (i, (key, _)) in entries.iter().enumerate() {
            index.insert(key.clone(), i);
            items
                .entry(key.item.clone())
                .and_modify(|range| range.end = i + 1)
                .or_insert(i..i + 1);
        }

        let (keys, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();

        Self {
            keys: keys.into(),
            index: Arc::new(index),
            items: Arc::new(items),
            values,
        }
    }

    /// The output of one axis.
    pub fn get(&self, key: &AxisKey) -> Option<&AxisOutput> {
        self.index.get(key).map(|&i| &self.values[i])
    }

    /// All outputs in layout order.
    pub fn iter(&self) -> impl Iterator<Item = (&AxisKey, &AxisOutput)> {
        self.keys.iter().zip(self.values.iter())
    }

    /// The outputs of one item (e.g. the one the UI watches).
    pub fn item(&self, id: &str) -> impl Iterator<Item = (&AxisKey, &AxisOutput)> {
        let range = self.items.get(id).cloned().unwrap_or(0..0);

        self.keys[range.clone()]
            .iter()
            .zip(self.values[range].iter())
    }

    /// Number of axes.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether there is no axis.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// Everything the engine keeps for one (item, side, axis).
struct Slot {
    domain: Domain,
    centerable: bool,

    /// Whether the filter uses the fast strength curve (eyelids).
    fast: bool,

    filter: Box<dyn AxisFilter>,

    /// Settings the current filter was built from; `None` before the first tick.
    applied: Option<FilterSettings>,

    /// The newest corrected sample, mapped and replayed into a rebuilt filter.
    last_raw: Option<(f32, f64)>,

    /// The newest sample as the source gave it, before the gaze correction.
    last_source: Option<f32>,

    /// Used when the calibration has no entry for this axis. Shared, so a slot
    /// can lend it to itself without a copy.
    fallback: Arc<AxisParams>,

    /// Graph-mode curve built from the points it was cached for.
    curve: Option<(Vec<Point>, MonotoneCubic)>,

    /// Output bounds of the latest tick, applied after the blend.
    clamp: [f32; 2],

    /// Eyelids only: the open level at the eye's gaze, as a share of the open level
    /// straight ahead (see [`crate::lid`]). 1 everywhere else.
    open_factor: f32,

    /// Whether the source provides this axis right now.
    active: bool,

    /// Derived axes only (the eyelid's widen): the slot it is worked out from. It gets
    /// that slot's samples, open level, calibration and filter.
    source: Option<usize>,

    /// Widen only: the span `[lo, hi]` of the lid's ratio to the open level over which
    /// the widen rises from 0 to 1, or `None` while the widen is off.
    widen_span: Option<[f32; 2]>,

    /// Eyelids and their widen: how far the widen's span moves up at the eye's gaze,
    /// as a share of the open level ([`WIDEN_MARGIN_PER_GAZE`]). 0 elsewhere.
    widen_margin: f32,
}

impl Slot {
    /// Forgets all filter state. The next tick builds a new filter, with
    /// nothing to replay, so an old value can't come back.
    fn reset_filter(&mut self) {
        self.applied = None;
        self.last_raw = None;
        self.last_source = None;
    }

    /// Builds the filter again when its settings changed, from the newest
    /// sample mapped with `params`, so it doesn't start from 0.
    fn sync_filter(&mut self, global: &Global, params: &AxisParams, mode: MapMode) {
        // `inherit` follows the global default, which may change any time.
        let effective = if params.filter.mode == FilterMode::Inherit {
            &global.filter_defaults
        } else {
            &params.filter
        };

        // Rebuilding is rare (settings edits), so the allocation is fine.
        if self.applied.as_ref() != Some(effective) {
            let filter_mode = match effective.mode {
                FilterMode::Inherit => FilterMode::Smooth,
                other => other,
            };

            self.filter = build(filter_mode, &effective.tuning, self.fast);
            self.applied = Some(effective.clone());

            if let Some((x, t)) = self.last_raw {
                let (_, mapped) = self.map(x, params, mode);

                self.filter.ingest(mapped, t);
            }
        }
    }

    /// The centered and the mapped value of raw sample `x`. An eyelid's sample is
    /// first moved for the open level at its eye's gaze, and `centered` shows that.
    fn map(&mut self, x: f32, params: &AxisParams, mode: MapMode) -> (f32, f32) {
        // The widen ignores the map mode and the curve: it starts where the open level
        // ends, which a curve flattens away. Up to the filter it is the lid's ratio to
        // the open level at this gaze, so the filter sees the lid itself; the step comes
        // after ([`Self::widen`]). A ratio doesn't hang on the closed level, which a
        // rescale pivots on and so magnifies with a narrow range (a missed closure in
        // the eyelid job). Looking down the lid drops, so an eye held wide there is wide
        // against the lower open level of that gaze.
        if self.source.is_some() {
            let open = params.range[1] * self.open_factor;
            let ratio = if open > 0.0 { x / open } else { 0.0 };

            return (x, ratio);
        }

        let x = if self.open_factor == 1.0 {
            x
        } else {
            lid::rescale(x, params.range, self.open_factor)
        };

        let centered = if self.centerable {
            x - params.center
        } else {
            x
        };

        let mapped = match mode {
            MapMode::Simple => params.map_simple(self.domain, centered),
            MapMode::Graph => {
                // The curve only changes when the user edits it.
                if self.curve.as_ref().is_none_or(|(p, _)| p != &params.curve) {
                    self.curve = Some((params.curve.clone(), MonotoneCubic::new(&params.curve)));
                }

                self.curve
                    .as_ref()
                    .map_or(centered, |(_, c)| c.eval(centered))
            }
        };

        (centered, mapped)
    }

    /// A widen slot's widen for `ratio`, the lid over the open level (1 is open).
    ///
    /// The step comes after the filter: a step before it would turn noise around the
    /// dead zone's end into widen that the filter can only average upward.
    fn widen(&self, ratio: f32) -> f32 {
        let margin = self.widen_margin;

        self.widen_span
            .map_or(0.0, |[lo, hi]| smoothstep(lo + margin, hi + margin, ratio))
    }

    /// Maps sample `x` that arrived at time `t`, corrected from `source`, feeds it to
    /// the filter and returns the mapped value.
    ///
    /// A later calibration edit doesn't redo the samples already in the filter;
    /// the next samples carry it, and the filter glides over.
    #[allow(clippy::too_many_arguments)]
    fn ingest(
        &mut self,
        source: f32,
        x: f32,
        t: f64,
        global: &Global,
        params: Option<&AxisParams>,
        mode: MapMode,
    ) -> f32 {
        let fallback = Arc::clone(&self.fallback);
        let params = params.unwrap_or(&fallback);

        self.sync_filter(global, params, mode);

        let (_, mapped) = self.map(x, params, mode);

        self.filter.ingest(mapped, t);
        self.last_raw = Some((x, t));
        self.last_source = Some(source);

        mapped
    }

    /// Runs the pipeline up to (not including) the left/right blend and the
    /// clamp; `final_value` is the clamped value, which the blend may redo.
    fn compute(
        &mut self,
        t: f64,
        global: &Global,
        params: Option<&AxisParams>,
        mode: MapMode,
    ) -> AxisOutput {
        let fallback = Arc::clone(&self.fallback);
        let params = params.unwrap_or(&fallback);

        self.sync_filter(global, params, mode);

        // Before the first sample the stages show what a raw 0 would give.
        let corrected = self.last_raw.map_or(0.0, |(x, _)| x);
        let raw = self.last_source.unwrap_or(corrected);
        let (centered, mut mapped) = self.map(corrected, params, mode);
        let mut value = if self.last_raw.is_some() {
            self.filter.output(t)
        } else {
            mapped
        };

        // The widen borrows the openness' calibration, but not its output bounds.
        self.clamp = if self.source.is_some() {
            mapped = self.widen(mapped);
            value = self.widen(value);

            self.domain.range().into()
        } else {
            params.clamp
        };

        AxisOutput {
            raw,
            corrected,
            centered,
            mapped,
            value,
            final_value: value.clamp(self.clamp[0], self.clamp[1]),
            active: self.active,
        }
    }
}

/// Layout of one item's slots, which are stored side-major.
struct ItemInfo {
    id: String,
    range: Range<usize>,
    axes: usize,
    lr_sync: bool,

    /// Per axis, how much of the left/right blend is allowed right now, from 0 to 1.
    weights: Vec<f32>,
}

/// Evaluates the calibration pipeline for every axis of a layout.
pub struct Engine {
    slots: Vec<Slot>,
    items: Vec<ItemInfo>,
    keys: Arc<[AxisKey]>,
    index: Arc<HashMap<AxisKey, usize>>,
    item_ranges: Arc<HashMap<String, Range<usize>>>,

    /// Where the eye post stage finds its inputs. `None` when the layout lacks gaze or
    /// eyelids, and then the stage does nothing.
    eye_slots: Option<EyeSlots>,
    eye: EyeStage,

    /// Time of the previous tick, for the steps that depend on elapsed time.
    last_tick: Option<f64>,

    /// What the lid stage knows of each eye, in the order of [`EYE_SIDES`].
    lids: [LidSide; 2],
}

/// What the lid stage keeps of one eye.
#[derive(Debug, Clone, Copy, Default)]
struct LidSide {
    /// The eye's gaze as the lid model reads it ([`lid::model_gaze`]) while its lid was
    /// clearly open, smoothed a little. A closing lid hides the pupil, so its gaze then
    /// means little; the same holds for a relaxed lid looking far down, which keeps the
    /// last gaze it trusted.
    held_gaze: Option<[f32; 2]>,

    /// The lid's newest mapped openness, before the filter.
    openness: Option<f32>,
}

impl Engine {
    /// Builds an engine with one slot per (item, side, axis) of `layout`.
    pub fn new(layout: &Layout) -> Self {
        let mut slots = Vec::new();
        let mut items = Vec::new();
        let mut keys = Vec::new();

        for item in layout.items() {
            let start = slots.len();

            for side in &item.sides {
                let side_start = slots.len();

                for axis in &item.axes {
                    // The layout checks that a derived axis sits beside its source.
                    let source = axis
                        .derived
                        .then(|| item.axes.iter().position(|a| a.id == DERIVED_WIDEN.2))
                        .flatten()
                        .map(|a| side_start + a);

                    keys.push(AxisKey::new(&item.id, &side.id, &axis.id));
                    slots.push(Slot {
                        domain: axis.domain,
                        centerable: axis.centerable,
                        fast: axis.fast_filter,
                        filter: build(FilterMode::None, &FilterSettings::default().tuning, false),
                        applied: None,
                        last_raw: None,
                        last_source: None,
                        fallback: Arc::new(AxisParams::default_for(axis.domain)),
                        curve: None,
                        clamp: axis.domain.range().into(),
                        open_factor: 1.0,
                        active: true,
                        source,
                        widen_span: None,
                        widen_margin: 0.0,
                    });
                }
            }

            items.push(ItemInfo {
                id: item.id.clone(),
                range: start..slots.len(),
                axes: item.axes.len(),
                lr_sync: item.lr_sync && item.sides.len() == 2 && item.id != GAZE_ITEM,
                weights: vec![1.0; item.axes.len()],
            });
        }

        let index: HashMap<AxisKey, usize> = keys.iter().cloned().zip(0..).collect();
        let item_ranges = items
            .iter()
            .map(|info| (info.id.clone(), info.range.clone()))
            .collect();
        let eye_slots = eye_slots(&index);

        Self {
            slots,
            items,
            keys: keys.into(),
            index: Arc::new(index),
            item_ranges: Arc::new(item_ranges),
            eye_slots,
            eye: EyeStage::default(),
            last_tick: None,
            lids: [LidSide::default(); 2],
        }
    }

    /// Says which axes the source provides right now; `None` means all of them.
    ///
    /// An axis that comes back starts from a clean filter, so it doesn't glide in
    /// from whatever it held when it went away.
    pub fn set_active(&mut self, mask: Option<&BTreeSet<AxisKey>>) {
        for i in 0..self.slots.len() {
            // A derived axis comes from its source, so it is there exactly when that is.
            let key = &self.keys[self.slots[i].source.unwrap_or(i)];
            let active = mask.is_none_or(|mask| mask.contains(key));
            let slot = &mut self.slots[i];

            if active && !slot.active {
                slot.reset_filter();
            }
            slot.active = active;
        }
    }

    /// Clears the filter state of one item's axes, after a change that makes
    /// its old raw values meaningless, such as another model.
    pub fn reset_item(&mut self, id: &str) {
        if let Some(range) = self.item_ranges.get(id).cloned() {
            self.slots[range].iter_mut().for_each(Slot::reset_filter);
        }

        if let Some(info) = self.items.iter_mut().find(|info| info.id == id) {
            info.weights.iter_mut().for_each(|weight| *weight = 1.0);
        }

        if id == GAZE_ITEM {
            self.eye.reset();
        }

        if id == GAZE_ITEM || id == EYELID_ITEM {
            self.lids = [LidSide::default(); 2];
        }
    }

    /// Clears the filter state of every axis, after switching to another source.
    pub fn reset_all(&mut self) {
        self.slots.iter_mut().for_each(Slot::reset_filter);

        for info in &mut self.items {
            info.weights.iter_mut().for_each(|weight| *weight = 1.0);
        }

        self.eye.reset();
        self.lids = [LidSide::default(); 2];
    }

    /// Feeds raw samples that arrived at time `t` (seconds), mapped with
    /// `calibration`. Keys the layout does not have, and axes that are inactive,
    /// are ignored.
    pub fn ingest(&mut self, source: &RawFrame, t: f64, calibration: &Calibration) {
        let frame = self.correct_gaze(source, calibration);
        let frame = frame.as_ref();

        // The lids' open levels come from this frame's gaze, so the gaze goes first.
        if let Some(eye) = self.eye_slots {
            self.update_lid_stage(&eye, frame, calibration);
        }

        for (key, x) in frame.iter() {
            if let Some(&i) = self.index.get(key) {
                let slot = &mut self.slots[i];

                // A derived axis gets its samples from its source, never from a model.
                if !slot.active || slot.source.is_some() {
                    continue;
                }

                let (params, mode) = params_of(calibration, key);
                let raw = source.get(key).unwrap_or(x);
                let mapped = slot.ingest(raw, x, t, &calibration.global, params, mode);

                if let Some(side) = self
                    .eye_slots
                    .and_then(|eye| eye.lid.iter().position(|&lid| lid == i))
                {
                    self.lids[side].openness = Some(mapped);
                }

                self.ingest_derived(i, key, raw, x, t, calibration);
            }
        }
    }

    /// Feeds the axes worked out from slot `source` (key `key`) the sample it just got.
    fn ingest_derived(
        &mut self,
        source: usize,
        key: &AxisKey,
        raw: f32,
        x: f32,
        t: f64,
        calibration: &Calibration,
    ) {
        let (params, _) = params_of(calibration, key);
        let open_factor = self.slots[source].open_factor;
        let widen_margin = self.slots[source].widen_margin;

        for slot in self
            .slots
            .iter_mut()
            .filter(|slot| slot.source == Some(source))
        {
            if !slot.active {
                continue;
            }

            let fallback = Arc::clone(&slot.fallback);

            slot.open_factor = open_factor;
            slot.widen_margin = widen_margin;
            slot.widen_span = widen_span(calibration, key, params.unwrap_or(&fallback));
            slot.ingest(raw, x, t, &calibration.global, params, MapMode::Simple);
        }
    }

    /// `frame` with each eye's gaze corrected by its side's gaze fit, or `frame`
    /// itself when no eye has one.
    ///
    /// The fit needs x and y together. When a frame brings only one of them, the
    /// other is the newest one before it. Only the axes the frame brought are set,
    /// so an axis isn't fed a sample that didn't arrive.
    fn correct_gaze<'a>(
        &self,
        frame: &'a RawFrame,
        calibration: &Calibration,
    ) -> Cow<'a, RawFrame> {
        let Some(eye) = self.eye_slots else {
            return Cow::Borrowed(frame);
        };
        let mut corrected = Cow::Borrowed(frame);

        for (side, indices) in EYE_SIDES.iter().zip(eye.gaze) {
            let Some(fit) = calibration
                .items
                .get(GAZE_ITEM)
                .and_then(|item| item.sides.get(*side))
                .and_then(|side| side.gaze_fit)
            else {
                continue;
            };

            let keys = indices.map(|index| &self.keys[index]);
            let arrived = keys.map(|key| frame.get(key));
            if arrived.iter().all(Option::is_none) {
                continue;
            }

            let latest = [0, 1].map(|a| arrived[a].or(self.slots[indices[a]].last_source));
            let [Some(x), Some(y)] = latest else {
                continue;
            };
            let gaze = fit.apply([x, y]);

            for a in 0..2 {
                if arrived[a].is_some() {
                    corrected.to_mut().values.insert(keys[a].clone(), gaze[a]);
                }
            }
        }

        corrected
    }

    /// Updates each eye's held gaze from `frame` and sets its lid's open level.
    fn update_lid_stage(&mut self, eye: &EyeSlots, frame: &RawFrame, calibration: &Calibration) {
        // Whether a lid is open enough is judged on this frame's lid when it has one,
        // so the frame in which the eye closes doesn't move the held gaze either.
        for (side, &lid_index) in eye.lid.iter().enumerate() {
            let key = &self.keys[lid_index];

            if let Some(raw) = frame.get(key)
                && self.slots[lid_index].active
            {
                let (params, mode) = params_of(calibration, key);

                self.lids[side].openness =
                    Some(map_with(&mut self.slots[lid_index], raw, params, mode));
            }
        }

        for (side, [x_index, y_index]) in eye.gaze.iter().copied().enumerate() {
            let x_key = &self.keys[x_index];
            let y_key = &self.keys[y_index];

            let (Some(x), Some(y)) = (frame.get(x_key), frame.get(y_key)) else {
                continue;
            };
            if !self.slots[x_index].active || !self.slots[y_index].active {
                continue;
            }

            if self.lids[side]
                .openness
                .is_some_and(|openness| openness < LID_OPEN_ENOUGH)
            {
                continue;
            }

            // The model reads the gaze before the curve, which keeps following the eye
            // where the curve has flattened.
            let x_fallback = Arc::clone(&self.slots[x_index].fallback);
            let y_fallback = Arc::clone(&self.slots[y_index].fallback);
            let gaze = [
                lid::model_gaze(params_of(calibration, x_key).0.unwrap_or(&x_fallback), x),
                lid::model_gaze(params_of(calibration, y_key).0.unwrap_or(&y_fallback), y),
            ];

            let lid = &mut self.lids[side];
            lid.held_gaze = Some(match lid.held_gaze {
                Some(held) => [0, 1].map(|a| held[a] + (gaze[a] - held[a]) * HELD_GAZE_STEP),
                None => gaze,
            });
        }

        for (side, &lid_index) in eye.lid.iter().enumerate() {
            let model = calibration
                .items
                .get(GAZE_ITEM)
                .and_then(|item| item.sides.get(EYE_SIDES[side]))
                .and_then(|side| side.lid_by_gaze);
            let own = self.lids[side];
            let other = self.lids[1 - side];

            // Both eyes look up and down together, and the more open one sees its pupil
            // better, so the vertical gaze comes from that one.
            let gaze = own.held_gaze.map(|gaze| {
                let vertical = match (other.held_gaze, other.openness, own.openness) {
                    (Some(other_gaze), Some(theirs), Some(mine)) if theirs > mine => other_gaze[1],
                    _ => gaze[1],
                };

                [gaze[0], vertical]
            });

            let factor = match (model, gaze) {
                (Some(model), Some(gaze)) => model.factor(gaze),
                _ => 1.0,
            };
            let margin = gaze.map_or(0.0, |[x, y]| {
                WIDEN_MARGIN_PER_GAZE * (x.hypot(y) - WIDEN_MARGIN_FROM).max(0.0)
            });

            self.slots[lid_index].open_factor = factor;
            self.slots[lid_index].widen_margin = margin;
        }
    }

    /// Evaluates every axis at time `t` (seconds) with `calibration`.
    pub fn tick(&mut self, t: f64, calibration: &Calibration) -> Outputs {
        // The first tick has no past, so nothing that depends on time moves yet.
        let dt = self.last_tick.map_or(0.0, |last| (t - last).max(0.0));
        self.last_tick = Some(t);

        let mut values = Vec::with_capacity(self.slots.len());

        for (i, slot) in self.slots.iter_mut().enumerate() {
            let key = &self.keys[slot.source.unwrap_or(i)];
            let (params, mode) = params_of(calibration, key);

            if slot.source.is_some() {
                let fallback = Arc::clone(&slot.fallback);

                slot.widen_span = widen_span(calibration, key, params.unwrap_or(&fallback));
            }

            values.push(slot.compute(t, &calibration.global, params, mode));
        }

        // Blend after the loop because it needs both sides' values.
        for info in self.items.iter_mut().filter(|info| info.lr_sync) {
            let item = calibration.items.get(&info.id);
            let sync = item.map_or(0.0, |item| item.lr_sync.clamp(0.0, 1.0));
            let divergence = item.map(|item| item.max_divergence);

            for (a, state) in info.weights.iter_mut().enumerate() {
                let (left, right) = (info.range.start + a, info.range.start + info.axes + a);

                // A side with no data has nothing to give. The live side keeps its
                // own value, so a missing eye can't drag the other one with it.
                if !values[left].active || !values[right].active {
                    continue;
                }

                let weight = divergence_weight(
                    state,
                    divergence,
                    values[left].value,
                    values[right].value,
                    dt,
                );
                let mean = (values[left].value + values[right].value) / 2.0;

                // The blend starts from the unclamped values and is clamped last,
                // so each side ends inside its own bounds.
                for index in [left, right] {
                    let [lo, hi] = self.slots[index].clamp;
                    let blended =
                        values[index].value + (mean - values[index].value) * sync * weight;

                    values[index].final_value = blended.clamp(lo, hi);
                }
            }
        }

        // The eye stage runs last, so it sees the blended values and its output is what
        // the calibration page and OSC get.
        if let Some(eye) = self.eye_slots
            && let Some(frame) = eye_frame(&values, &self.slots, &eye)
        {
            let result = self.eye.apply(dt, &calibration.eye, &frame);

            for (side_slots, side_values) in eye.gaze.iter().zip(result) {
                for (&index, value) in side_slots.iter().zip(side_values) {
                    if let Some(output) = values.get_mut(index) {
                        output.final_value = value;
                    }
                }
            }
        }

        Outputs {
            keys: Arc::clone(&self.keys),
            index: Arc::clone(&self.index),
            items: Arc::clone(&self.item_ranges),
            values,
        }
    }
}

/// The mapped value of `x` through `slot` with its axis' calibration.
fn map_with(slot: &mut Slot, x: f32, params: Option<&AxisParams>, mode: MapMode) -> f32 {
    let fallback = Arc::clone(&slot.fallback);

    slot.map(x, params.unwrap_or(&fallback), mode).1
}

/// The calibration of one axis, if it has one, and its side's map mode.
fn params_of<'a>(calibration: &'a Calibration, key: &AxisKey) -> (Option<&'a AxisParams>, MapMode) {
    let side = calibration
        .items
        .get(&key.item)
        .and_then(|item| item.sides.get(&key.side));

    (
        side.and_then(|side| side.axes.get(&key.axis)),
        side.map_or(MapMode::Simple, |side| side.mode),
    )
}

/// The span over which an eyelid's widen rises, as ratios to the open level, for the
/// openness at `key` with calibration `params`; `None` while the widen is off or the
/// span makes no sense.
///
/// It starts past the dead zone above the open level, and no lower than the side's
/// relaxed ceiling, and ends at the side's measured wide level, or at
/// [`FALLBACK_WIDE_RATIO`] times open when there is none or it is below
/// [`MIN_WIDE_RATIO`] times open. The eye's gaze moves both ends up (`widen_margin`).
fn widen_span(calibration: &Calibration, key: &AxisKey, params: &AxisParams) -> Option<[f32; 2]> {
    let eye = &calibration.eye;
    if !eye.widen {
        return None;
    }

    let open = params.range[1];
    if open.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }

    let measured = calibration
        .items
        .get(&key.item)
        .and_then(|item| item.sides.get(&key.side))
        .and_then(|side| side.wide)
        .filter(|&wide| wide > open);
    let wide = measured
        .map(|wide| wide / open)
        .filter(|&ratio| ratio >= MIN_WIDE_RATIO)
        .unwrap_or(FALLBACK_WIDE_RATIO);

    if wide.partial_cmp(&1.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }

    // The widen never starts below what a relaxed open eye reached in the eyelid job.
    let ceiling = calibration
        .items
        .get(&key.item)
        .and_then(|item| item.sides.get(&key.side))
        .and_then(|side| side.open_ceiling)
        .map_or(1.0, |ceiling| ceiling / open);
    let lo = (1.0 + eye.widen_dead_zone * (wide - 1.0)).max(ceiling);

    Some([lo, wide.max(lo + MIN_WIDEN_SPAN)])
}

/// Where the eye stage's gaze and lid axes are, if the layout has all of them.
fn eye_slots(index: &HashMap<AxisKey, usize>) -> Option<EyeSlots> {
    let at =
        |item: &str, side: &str, axis: &str| index.get(&AxisKey::new(item, side, axis)).copied();

    Some(EyeSlots {
        gaze: [
            [at(GAZE_ITEM, "left", "x")?, at(GAZE_ITEM, "left", "y")?],
            [at(GAZE_ITEM, "right", "x")?, at(GAZE_ITEM, "right", "y")?],
        ],
        lid: [
            at(EYELID_ITEM, "left", "openness")?,
            at(EYELID_ITEM, "right", "openness")?,
        ],
    })
}

/// The eye stage's inputs from this tick's outputs. A gaze or lid that is missing
/// counts as inactive, and an inactive lid counts as open.
fn eye_frame(values: &[AxisOutput], slots: &[Slot], eye: &EyeSlots) -> Option<EyeFrame> {
    let mut frame = EyeFrame {
        gaze: [[0.0; 2]; 2],
        lid: [1.0; 2],
        clamp: [[[-1.0, 1.0]; 2]; 2],
        active: true,
    };

    let sides = frame
        .gaze
        .iter_mut()
        .zip(frame.clamp.iter_mut())
        .zip(eye.gaze);

    for ((gaze, clamp), indices) in sides {
        for ((value, bounds), &index) in gaze.iter_mut().zip(clamp.iter_mut()).zip(indices.iter()) {
            let output = values.get(index)?;

            frame.active &= output.active;
            *value = output.final_value;
            *bounds = slots.get(index)?.clamp;
        }
    }

    for (lid, &index) in frame.lid.iter_mut().zip(eye.lid.iter()) {
        let output = values.get(index)?;

        if output.active {
            *lid = output.final_value;
        }
    }

    Some(frame)
}

/// The share of an item's left/right blend that an axis keeps, from 0 to 1.
///
/// With max divergence on, the blend lets go as the sides pull apart: it drops at
/// once, and rises back over [`WEIGHT_RISE_SEC`]. Off, the blend is always whole.
fn divergence_weight(
    state: &mut f32,
    divergence: Option<MaxDivergence>,
    left: f32,
    right: f32,
    dt: f64,
) -> f32 {
    match divergence {
        Some(setting) if setting.enabled => {
            let gap = (left - right).abs();
            let target = 1.0 - smoothstep(0.5 * setting.value, setting.value, gap);

            if target < *state {
                *state = target;
            } else {
                let rise = 1.0 - (-dt / WEIGHT_RISE_SEC).exp();

                *state += (target - *state) * rise as f32;
            }

            *state
        }
        _ => {
            *state = 1.0;

            1.0
        }
    }
}
