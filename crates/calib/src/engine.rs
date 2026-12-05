//! The calibration engine: raw samples in, calibrated values out.
//!
//! Per axis: raw -> filter -> minus center -> map -> clamp, then the two
//! sides of an item may be blended. Raw samples arrive through [`Engine::ingest`]
//! at the input rate; [`Engine::tick`] evaluates everything at the engine rate.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::curve::{MonotoneCubic, Point};
use crate::eye::{EyeFrame, EyeSlots, EyeStage, smoothstep};
use crate::filter::{AxisFilter, FilterMode, FilterSettings, build};
use crate::layout::{Domain, Layout};
use crate::params::{AxisParams, Calibration, Global, MapMode, MaxDivergence};

/// The item the eye post stage reads its gaze from. It never gets left/right sync,
/// because the stage already blends the two eyes in a way sync would undo.
const GAZE_ITEM: &str = "gaze";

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
    /// After the filter.
    pub filtered: f32,

    /// After subtracting the center (equals `filtered` if not centerable).
    pub centered: f32,

    /// After the map (sensitivity range or curve), before the blend and the clamp.
    pub value: f32,

    /// `value` after this side's clamp, without the blend: what this side
    /// alone outputs, which the graph editor marks on its curve.
    pub clamped: f32,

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
            filtered: 0.0,
            centered: 0.0,
            value: 0.0,
            clamped: 0.0,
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
    filter: Box<dyn AxisFilter>,

    /// Settings the current filter was built from; `None` before the first tick.
    applied: Option<FilterSettings>,

    /// The newest raw sample, replayed into a rebuilt filter.
    last_raw: Option<(f32, f64)>,

    /// Used when the calibration has no entry for this axis.
    fallback: AxisParams,

    /// Graph-mode curve built from the points it was cached for.
    curve: Option<(Vec<Point>, MonotoneCubic)>,

    /// Output bounds of the latest tick, applied after the blend.
    clamp: [f32; 2],

    /// Whether the source provides this axis right now.
    active: bool,
}

impl Slot {
    /// Forgets all filter state. The next tick builds a new filter, with
    /// nothing to replay, so an old value can't come back.
    fn reset_filter(&mut self) {
        self.applied = None;
        self.last_raw = None;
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
        let params = params.unwrap_or(&self.fallback);

        // `inherit` follows the global default, which may change any time.
        let effective = if params.filter.mode == FilterMode::Inherit {
            &global.filter_defaults
        } else {
            &params.filter
        };

        // Rebuilding is rare (settings edits), so the allocation is fine; the
        // replay keeps the new filter from starting at 0.
        if self.applied.as_ref() != Some(effective) {
            let mode = match effective.mode {
                FilterMode::Inherit => FilterMode::Smooth,
                other => other,
            };

            self.filter = build(mode, &effective.tuning);
            if let Some((x, t_in)) = self.last_raw {
                self.filter.ingest(x, t_in);
            }
            self.applied = Some(effective.clone());
        }

        let filtered = self.filter.output(t);
        let centered = if self.centerable {
            filtered - params.center
        } else {
            filtered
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
        self.clamp = params.clamp;

        AxisOutput {
            filtered,
            centered,
            value: mapped,
            clamped: params.clamp_output(mapped),
            final_value: params.clamp_output(mapped),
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
                for axis in &item.axes {
                    keys.push(AxisKey::new(&item.id, &side.id, &axis.id));
                    slots.push(Slot {
                        domain: axis.domain,
                        centerable: axis.centerable,
                        filter: build(FilterMode::None, &FilterSettings::default().tuning),
                        applied: None,
                        last_raw: None,
                        fallback: AxisParams::default_for(axis.domain),
                        curve: None,
                        clamp: axis.domain.range().into(),
                        active: true,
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
        }
    }

    /// Says which axes the source provides right now; `None` means all of them.
    ///
    /// An axis that comes back starts from a clean filter, so it doesn't glide in
    /// from whatever it held when it went away.
    pub fn set_active(&mut self, mask: Option<&BTreeSet<AxisKey>>) {
        for (key, slot) in self.keys.iter().zip(self.slots.iter_mut()) {
            let active = mask.is_none_or(|mask| mask.contains(key));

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
    }

    /// Clears the filter state of every axis, after switching to another source.
    pub fn reset_all(&mut self) {
        self.slots.iter_mut().for_each(Slot::reset_filter);

        for info in &mut self.items {
            info.weights.iter_mut().for_each(|weight| *weight = 1.0);
        }

        self.eye.reset();
    }

    /// Feeds raw samples that arrived at time `t` (seconds). Keys the layout
    /// does not have, and axes that are inactive, are ignored.
    pub fn ingest(&mut self, frame: &RawFrame, t: f64) {
        for (key, x) in frame.iter() {
            if let Some(&i) = self.index.get(key) {
                let slot = &mut self.slots[i];

                if !slot.active {
                    continue;
                }

                slot.filter.ingest(x, t);
                slot.last_raw = Some((x, t));
            }
        }
    }

    /// Evaluates every axis at time `t` (seconds) with `calibration`.
    pub fn tick(&mut self, t: f64, calibration: &Calibration) -> Outputs {
        // The first tick has no past, so nothing that depends on time moves yet.
        let dt = self.last_tick.map_or(0.0, |last| (t - last).max(0.0));
        self.last_tick = Some(t);

        let mut values = Vec::with_capacity(self.slots.len());

        for (key, slot) in self.keys.iter().zip(self.slots.iter_mut()) {
            let side = calibration
                .items
                .get(&key.item)
                .and_then(|item| item.sides.get(&key.side));
            let params = side.and_then(|side| side.axes.get(&key.axis));
            let mode = side.map_or(MapMode::Simple, |side| side.mode);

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
            at("eyelid", "left", "openness")?,
            at("eyelid", "right", "openness")?,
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
