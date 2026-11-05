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
use crate::filter::{AxisFilter, FilterMode, FilterSettings, build};
use crate::layout::{Domain, Layout};
use crate::params::{AxisParams, Calibration, Global, MapMode};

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
}

/// Evaluates the calibration pipeline for every axis of a layout.
pub struct Engine {
    slots: Vec<Slot>,
    items: Vec<ItemInfo>,
    keys: Arc<[AxisKey]>,
    index: Arc<HashMap<AxisKey, usize>>,
    item_ranges: Arc<HashMap<String, Range<usize>>>,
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
                lr_sync: item.lr_sync && item.sides.len() == 2,
            });
        }

        let index = keys.iter().cloned().zip(0..).collect();
        let item_ranges = items
            .iter()
            .map(|info| (info.id.clone(), info.range.clone()))
            .collect();

        Self {
            slots,
            items,
            keys: keys.into(),
            index: Arc::new(index),
            item_ranges: Arc::new(item_ranges),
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
    }

    /// Clears the filter state of every axis, after switching to another source.
    pub fn reset_all(&mut self) {
        self.slots.iter_mut().for_each(Slot::reset_filter);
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
        for info in self.items.iter().filter(|info| info.lr_sync) {
            let sync = calibration
                .items
                .get(&info.id)
                .map_or(0.0, |item| item.lr_sync.clamp(0.0, 1.0));

            for a in 0..info.axes {
                let (left, right) = (info.range.start + a, info.range.start + info.axes + a);

                // A side with no data has nothing to give. The live side keeps its
                // own value, so a missing eye can't drag the other one with it.
                if !values[left].active || !values[right].active {
                    continue;
                }

                let mean = (values[left].value + values[right].value) / 2.0;

                // The blend starts from the unclamped values and is clamped last,
                // so each side ends inside its own bounds.
                for index in [left, right] {
                    let [lo, hi] = self.slots[index].clamp;
                    let blended = values[index].value + (mean - values[index].value) * sync;

                    values[index].final_value = blended.clamp(lo, hi);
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
