//! The axis registry against the layout and the model contracts.

use std::collections::HashSet;

use calib::Layout;
use tracking::axes::{AXES, AxisSource, FACE_OUTPUTS, FaceValue, OscOutput, missing_from, origin};

/// The per-eye outputs in NEXT's metadata. It also has `gaze_x` and `gaze_y`,
/// the two eyes combined, which the registry doesn't use.
const NEXT_PER_EYE: [&str; 10] = [
    "eyebrow_l",
    "eyelid_l",
    "squeeze_l",
    "eyebrow_r",
    "eyelid_r",
    "squeeze_r",
    "gaze_x_l",
    "gaze_y_l",
    "gaze_x_r",
    "gaze_y_r",
];

// The engine ignores keys its layout doesn't have, so a row missing from the
// layout would be a value lost without a word.
#[test]
fn every_row_is_in_the_embedded_layout() {
    assert_eq!(missing_from(&Layout::embedded()), Vec::<String>::new());
}

// The other way round: a layout axis without a row could never get a value.
#[test]
fn every_embedded_layout_axis_has_a_row() {
    let layout = Layout::embedded();

    for item in layout.items() {
        for side in &item.sides {
            for axis in &item.axes {
                let found = AXES
                    .iter()
                    .any(|def| def.item == item.id && def.side == side.id && def.axis == axis.id);

                assert!(found, "{}/{}/{}", item.id, side.id, axis.id);
            }
        }
    }
}

// Two rows for one axis would mean two sources fighting over it.
#[test]
fn rows_are_unique() {
    let mut seen = HashSet::new();

    for def in AXES {
        assert!(seen.insert((def.item, def.side, def.axis)), "{def:?}");
    }
}

// All 45 face outputs are used, each exactly once, so none is dropped or doubled.
#[test]
fn face_outputs_are_each_used_once() {
    let mut seen = HashSet::new();
    let mut add = |index: usize| {
        assert!(index < FACE_OUTPUTS, "{index} is past the model's outputs");
        assert!(seen.insert(index), "output {index} is used twice");
    };

    for def in AXES {
        match def.source {
            AxisSource::Face(FaceValue::Output(index)) => add(index),
            AxisSource::Face(FaceValue::Difference { positive, negative }) => {
                add(positive);
                add(negative);
            }
            AxisSource::Eye { .. } | AxisSource::Derived { .. } => {}
        }
    }

    assert_eq!(seen.len(), FACE_OUTPUTS);
}

// Each per-eye output NEXT names has one row, so a typo can't lose a value.
#[test]
fn next_outputs_are_each_used_once() {
    let used: Vec<&str> = AXES
        .iter()
        .filter_map(|def| match def.source {
            AxisSource::Eye { next, .. } => Some(next),
            AxisSource::Face(_) | AxisSource::Derived { .. } => None,
        })
        .collect();

    assert_eq!(used.len(), NEXT_PER_EYE.len());
    for name in NEXT_PER_EYE {
        assert!(used.contains(&name), "{name}");
    }
}

// LEAP's seven points give gaze and lids only, and the output layer must know.
#[test]
fn leap_provides_gaze_and_eyelids_only() {
    for def in AXES {
        if let AxisSource::Eye { leap, .. } = def.source {
            assert_eq!(leap, matches!(def.item, "gaze" | "eyelid"), "{def:?}");
        }
    }
}

// Two axes on one OSC address would overwrite each other in VRCFaceTracking.
#[test]
fn osc_addresses_are_unique_and_well_formed() {
    let mut seen = HashSet::new();
    let mut add = |address: &'static str| {
        assert!(address.starts_with('/'), "{address}");
        assert!(seen.insert(address), "{address} is used twice");
    };

    for def in AXES {
        match def.osc {
            OscOutput::Direct(address)
            | OscOutput::Positive(address)
            | OscOutput::Negative(address) => add(address),
            OscOutput::Split { positive, negative } => {
                add(positive);
                add(negative);
            }
        }
    }

    // 45 face addresses, 10 eye addresses and the two widen addresses.
    assert_eq!(seen.len(), FACE_OUTPUTS + NEXT_PER_EYE.len() + 2);
}

// A derived row is worked out from a model row of its own item and side, and the
// engine's layout must agree that it is derived.
#[test]
fn derived_rows_follow_a_model_row() {
    let layout = Layout::embedded();
    let mut derived = 0;

    for def in AXES {
        let AxisSource::Derived { from } = def.source else {
            continue;
        };
        derived += 1;

        assert!(
            matches!(origin(def), AxisSource::Eye { leap: true, .. }),
            "{def:?}"
        );
        assert_ne!(from, def.axis);

        let axis = layout.item(def.item).and_then(|item| item.axis(def.axis));
        assert!(axis.is_some_and(|axis| axis.derived), "{def:?}");
    }

    assert_eq!(derived, 2);
}

// A user's layout may drop an axis or change its domain, and both count as missing.
#[test]
fn missing_from_names_absent_and_changed_axes() {
    let text = r#"{ "version": 1, "groups": [ { "id": "g", "label": "G", "items": [
        { "id": "jaw_open", "label": "J", "sides": [ { "id": "center", "label": "C" } ],
          "axes": [ { "id": "openness", "label": "O", "domain": "signed" } ] }
    ] } ] }"#;
    let missing = missing_from(&Layout::parse(text).unwrap());

    assert_eq!(missing.len(), AXES.len());
    assert!(missing.contains(&"jaw_open/center/openness".to_owned()));
    assert!(missing.contains(&"gaze/left/x".to_owned()));
}
