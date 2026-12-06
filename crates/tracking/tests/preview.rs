//! The preview's names and values against the registry.

use std::collections::HashSet;

use tracking::axes::{AXES, OscOutput};
use tracking::preview::names;

// Each value is found by its name, so a name used twice would hide one of them.
#[test]
fn names_are_unique_and_have_no_slash() {
    let names = names();
    let unique: HashSet<_> = names.iter().collect();

    assert_eq!(unique.len(), names.len());
    assert!(names.iter().all(|name| !name.starts_with('/')));
}

// The preview shows exactly the addresses the output sends.
#[test]
fn names_are_the_sent_addresses() {
    let sent: Vec<_> = AXES
        .iter()
        .flat_map(|def| def.osc.messages(0.0))
        .map(|(address, _)| address.trim_start_matches('/'))
        .collect();

    assert_eq!(names(), sent);
}

// Only the receiver lacks a raised brow, so the preview keeps the side the output drops.
#[test]
fn a_negative_only_address_keeps_the_signed_value() {
    let output = OscOutput::Negative("/brow");

    assert_eq!(output.preview(0.4).collect::<Vec<_>>(), [("/brow", 0.4)]);
    assert_eq!(output.preview(-0.4).collect::<Vec<_>>(), [("/brow", -0.4)]);
}

// Every other kind is shown as it is sent.
#[test]
fn other_outputs_are_shown_as_sent() {
    let outputs = [
        OscOutput::Direct("/a"),
        OscOutput::Positive("/a"),
        OscOutput::Split {
            positive: "/a",
            negative: "/b",
        },
    ];

    for output in outputs {
        for value in [-0.5, 0.5] {
            assert!(
                output.preview(value).eq(output.messages(value)),
                "{output:?} {value}"
            );
        }
    }
}
