//! The JSON-configurable calibration layout: which groups, items, sides and
//! axes exist and which tools the UI offers for them.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// The only layout format version this build understands.
pub const LAYOUT_VERSION: u32 = 1;

/// The one derived axis the engine knows: (item, axis, the axis it is worked out from).
pub const DERIVED_WIDEN: (&str, &str, &str) = ("eyelid", "widen", "openness");

/// The layout shipped inside the binary.
const EMBEDDED_JSON: &str = include_str!("../schema/default_layout.json");

/// Why a layout was rejected.
#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    /// The text is not JSON of the expected shape.
    #[error("layout JSON: {0}")]
    Json(#[from] serde_json::Error),

    /// The layout parsed but breaks a rule; `path` points at the culprit.
    #[error("{path}: {reason}")]
    Invalid {
        /// Location inside the layout, e.g. `groups[0].items[2].axes`.
        path: String,
        /// What is wrong there.
        reason: String,
    },
}

/// Shorthand for building a [`LayoutError::Invalid`].
fn invalid(path: impl Into<String>, reason: impl Into<String>) -> LayoutError {
    LayoutError::Invalid {
        path: path.into(),
        reason: reason.into(),
    }
}

/// Value range shared by the input and the output of an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Domain {
    /// `[0, 1]`.
    Unit,

    /// `[-1, 1]`.
    Signed,
}

impl Domain {
    /// The `(low, high)` bounds of the domain.
    pub fn range(self) -> (f32, f32) {
        match self {
            Self::Unit => (0.0, 1.0),
            Self::Signed => (-1.0, 1.0),
        }
    }
}

/// How an item's data can be calibrated automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoMethod {
    /// The user looks around while the extent of the motion is measured.
    LookAround,

    /// The user opens and closes the eyes.
    Eyelid,

    /// The user makes the item's expression a few times.
    Expression,
}

/// A button the UI shows for an item.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    /// Sets the center to where the user looks after a short countdown.
    Recenter,

    /// Runs an automatic calibration.
    #[serde(rename_all = "camelCase")]
    AutoCalibrate {
        /// Which procedure to run.
        method: AutoMethod,
    },
}

/// One side of an item (left eye, right eye, a single center, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    /// Stable identifier, unique among the item's sides.
    pub id: String,

    /// An i18n key or plain text.
    pub label: String,
}

/// One calibrated value of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Axis {
    /// Stable identifier, unique among the item's axes.
    pub id: String,

    /// An i18n key or plain text.
    pub label: String,

    /// Value range of input and output.
    pub domain: Domain,

    /// Whether the axis has a center offset (e.g. the gaze, not the eyelid).
    #[serde(default)]
    pub centerable: bool,

    /// Whether the filter follows fast moves sooner (eyelids, so a blink isn't
    /// smoothed away).
    #[serde(default)]
    pub fast_filter: bool,

    /// Whether the engine works the axis out from the item's other axes instead of
    /// reading it from a model (the eyelid's widen). Its map comes from those axes,
    /// so it has no range or curve of its own to calibrate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub derived: bool,
}

/// A calibratable thing: a set of sides that each carry the same axes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Stable identifier, unique in the whole layout (routes use it).
    pub id: String,

    /// An i18n key or plain text.
    pub label: String,

    /// The sides, in display order.
    #[serde(default)]
    pub sides: Vec<Side>,

    /// The axes every side carries, in display order.
    #[serde(default)]
    pub axes: Vec<Axis>,

    /// Both sides can be blended toward their mean (needs exactly 2 sides).
    #[serde(default)]
    pub lr_sync: bool,

    /// The UI shows a 2-D gaze view (needs signed axes `x` and `y`).
    #[serde(default)]
    pub gaze_view: bool,

    /// Buttons offered for this item.
    #[serde(default)]
    pub actions: Vec<Action>,

    /// Shown only in the advanced view.
    #[serde(default)]
    pub advanced: bool,

    /// Icon name for the item tile; the UI maps known names and falls back
    /// to a generic icon, so any string is accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl Item {
    /// The axis with identifier `id`.
    pub fn axis(&self, id: &str) -> Option<&Axis> {
        self.axes.iter().find(|axis| axis.id == id)
    }

    /// Whether at least one axis has a center offset.
    pub fn has_centerable_axis(&self) -> bool {
        self.axes.iter().any(|axis| axis.centerable)
    }
}

/// A titled collection of items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    /// Stable identifier, unique among the groups.
    pub id: String,

    /// An i18n key or plain text.
    pub label: String,

    /// The items, in display order.
    #[serde(default)]
    pub items: Vec<Item>,
}

/// The whole calibration layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    /// Format version, must equal [`LAYOUT_VERSION`].
    pub version: u32,

    /// The groups, in display order.
    #[serde(default)]
    pub groups: Vec<Group>,
}

impl Layout {
    /// Parses and validates a layout from JSON text.
    pub fn parse(text: &str) -> Result<Self, LayoutError> {
        let layout: Self = serde_json::from_str(text)?;

        layout.validate()?;

        Ok(layout)
    }

    /// The layout shipped inside the binary.
    ///
    /// # Panics
    ///
    /// Panics if the embedded file is broken; a test guards against that.
    pub fn embedded() -> Self {
        Self::parse(EMBEDDED_JSON).expect("embedded default layout must be valid")
    }

    /// All items of all groups, in display order.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.groups.iter().flat_map(|group| group.items.iter())
    }

    /// The item with identifier `id`.
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items().find(|item| item.id == id)
    }

    /// Checks every rule of the layout format.
    pub fn validate(&self) -> Result<(), LayoutError> {
        if self.version != LAYOUT_VERSION {
            return Err(invalid(
                "version",
                format!(
                    "unsupported version {}, expected {LAYOUT_VERSION}",
                    self.version
                ),
            ));
        }

        // Item ids are global because routes address an item by id alone.
        let mut group_ids = HashSet::new();
        let mut item_ids = HashSet::new();

        for (g, group) in self.groups.iter().enumerate() {
            let path = format!("groups[{g}]");

            check_id(&format!("{path}.id"), &group.id)?;
            if !group_ids.insert(group.id.as_str()) {
                return Err(invalid("groups", format!("duplicate id {:?}", group.id)));
            }

            for (i, item) in group.items.iter().enumerate() {
                let path = format!("{path}.items[{i}]");

                check_id(&format!("{path}.id"), &item.id)?;
                if !item_ids.insert(item.id.as_str()) {
                    return Err(invalid(
                        format!("{path}.id"),
                        format!("duplicate item id {:?}", item.id),
                    ));
                }

                validate_item(&path, item)?;
            }
        }

        Ok(())
    }
}

/// Rejects empty identifiers.
fn check_id(path: &str, id: &str) -> Result<(), LayoutError> {
    if id.is_empty() {
        return Err(invalid(path, "id must not be empty"));
    }

    Ok(())
}

/// Rejects empty or repeated ids in a list, reporting at the list's `path`.
fn check_unique<'a>(path: &str, ids: impl Iterator<Item = &'a str>) -> Result<(), LayoutError> {
    let mut seen = HashSet::new();

    for id in ids {
        check_id(&format!("{path}.id"), id)?;
        if !seen.insert(id) {
            return Err(invalid(path, format!("duplicate id {id:?}")));
        }
    }

    Ok(())
}

/// Rules of a single item (the item's own id is checked by the caller).
fn validate_item(path: &str, item: &Item) -> Result<(), LayoutError> {
    if item.sides.is_empty() {
        return Err(invalid(
            format!("{path}.sides"),
            "at least one side is required",
        ));
    }
    if item.axes.is_empty() {
        return Err(invalid(
            format!("{path}.axes"),
            "at least one axis is required",
        ));
    }

    check_unique(
        &format!("{path}.sides"),
        item.sides.iter().map(|s| s.id.as_str()),
    )?;
    check_unique(
        &format!("{path}.axes"),
        item.axes.iter().map(|a| a.id.as_str()),
    )?;

    // Actions are identified by their whole value (kind plus method).
    for (a, action) in item.actions.iter().enumerate() {
        if item.actions[..a].contains(action) {
            return Err(invalid(
                format!("{path}.actions"),
                format!("duplicate action {action:?}"),
            ));
        }
    }

    if item.lr_sync && item.sides.len() != 2 {
        return Err(invalid(
            format!("{path}.lrSync"),
            format!("requires exactly 2 sides, found {}", item.sides.len()),
        ));
    }

    if item.gaze_view {
        let signed = |id: &str| item.axis(id).is_some_and(|a| a.domain == Domain::Signed);

        if !signed("x") || !signed("y") {
            return Err(invalid(
                format!("{path}.gazeView"),
                "requires signed axes with ids \"x\" and \"y\"",
            ));
        }
    }

    // The engine only knows how to work out the eyelid's widen, from its openness. Any
    // other derived axis would silently stay at 0.
    for (a, axis) in item
        .axes
        .iter()
        .enumerate()
        .filter(|(_, axis)| axis.derived)
    {
        let known = item.id == DERIVED_WIDEN.0
            && axis.id == DERIVED_WIDEN.1
            && axis.domain == Domain::Unit
            && !axis.centerable
            && item
                .axis(DERIVED_WIDEN.2)
                .is_some_and(|source| !source.derived);

        if !known {
            return Err(invalid(
                format!("{path}.axes[{a}].derived"),
                "only a unit axis \"widen\" beside \"openness\" on the item \"eyelid\" can be derived",
            ));
        }
    }

    // Both actions move or measure a center, which only centerable axes have.
    for (a, action) in item.actions.iter().enumerate() {
        let needs_center = matches!(
            action,
            Action::Recenter
                | Action::AutoCalibrate {
                    method: AutoMethod::LookAround
                }
        );

        if needs_center && !item.has_centerable_axis() {
            return Err(invalid(
                format!("{path}.actions[{a}]"),
                "requires at least one centerable axis",
            ));
        }
    }

    Ok(())
}
