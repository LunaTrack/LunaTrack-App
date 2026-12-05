//! The values the avatar preview shows, laid out by the address names the OSC
//! output uses, so nothing outside the registry spells them.

use calib::Outputs;

use crate::axes::AXES;
use crate::osc::{KEYS, current};

/// The address names the preview shows, without the leading '/', in the order of
/// [`values`].
pub fn names() -> Vec<&'static str> {
    AXES.iter()
        .flat_map(|def| def.osc.preview(0.0))
        .map(|(address, _)| address.trim_start_matches('/'))
        .collect()
}

/// One value per name of [`names`]; `None` while its axis has nothing to show.
pub fn values(outputs: &Outputs) -> Vec<Option<f32>> {
    let mut values = Vec::new();

    for (def, key) in AXES.iter().zip(KEYS.iter()) {
        match current(outputs, key) {
            Some(value) => values.extend(def.osc.preview(value).map(|(_, value)| Some(value))),
            None => values.extend(def.osc.preview(0.0).map(|_| None)),
        }
    }

    values
}
