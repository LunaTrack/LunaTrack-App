//! Parsing and validation of the calibration layout.

use calib::{Action, AutoMethod, Domain, Layout, LayoutError};

/// A one-item layout with the given item JSON.
fn layout_with_item(item: &str) -> String {
    format!(r#"{{"version":1,"groups":[{{"id":"g","label":"g","items":[{item}]}}]}}"#)
}

/// The error text of a layout that must be rejected.
fn rejection(text: &str) -> String {
    Layout::parse(text)
        .expect_err("layout must be rejected")
        .to_string()
}

const SIDE: &str = r#"{"id":"s","label":"s"}"#;

#[test]
fn embedded_layout_parses_and_validates() {
    // Property: the layout shipped in the binary is valid and has the
    // structure the rest of the app relies on.
    let layout = Layout::embedded();

    layout.validate().expect("valid");
    assert_eq!(layout.groups.len(), 6);

    let gaze = layout.item("gaze").expect("gaze item");
    // Gaze has no L/R sync: the eye post stage blends the two eyes instead.
    assert!(!gaze.lr_sync && gaze.gaze_view);
    assert_eq!(gaze.sides.len(), 2);
    assert!(
        gaze.axes
            .iter()
            .all(|a| a.domain == Domain::Signed && a.centerable)
    );
    assert!(gaze.actions.contains(&Action::Recenter));
    assert!(gaze.actions.contains(&Action::AutoCalibrate {
        method: AutoMethod::LookAround
    }));

    assert_eq!(
        layout.item("eyelid").expect("eyelid").axes[0].domain,
        Domain::Unit
    );
    assert!(layout.item("jaw_open").is_some());

    // The eye group offers what NEXT provides beyond gaze and lids.
    assert!(layout.item("brow").is_some_and(|item| item.lr_sync));
    assert!(layout.item("squeeze").is_some_and(|item| item.lr_sync));

    // The sides of a twist move opposite ways, so blending them would cancel both.
    assert!(
        layout
            .item("tongue_twist")
            .is_some_and(|item| !item.lr_sync)
    );

    assert!(layout.item("nope").is_none());
}

#[test]
fn layout_round_trips_through_json() {
    // Property: serialising and re-parsing a layout yields the same layout.
    let layout = Layout::embedded();
    let text = serde_json::to_string(&layout).expect("serialize");

    assert_eq!(Layout::parse(&text).expect("parse"), layout);
}

#[test]
fn missing_optional_fields_take_defaults() {
    // Property: bool and list fields may be omitted in the JSON.
    let text = layout_with_item(&format!(
        r#"{{"id":"i","label":"i","sides":[{SIDE}],"axes":[{{"id":"a","label":"a","domain":"unit"}}]}}"#
    ));
    let layout = Layout::parse(&text).expect("valid");
    let item = layout.item("i").expect("item");

    assert!(!item.lr_sync && !item.gaze_view && !item.advanced);
    assert!(item.actions.is_empty());
    assert!(!item.axes[0].centerable);
}

#[test]
fn malformed_json_is_a_json_error() {
    // Property: text that is not a layout yields the Json variant.
    assert!(matches!(Layout::parse("{"), Err(LayoutError::Json(_))));
    assert!(matches!(
        Layout::parse(r#"{"groups":[]}"#),
        Err(LayoutError::Json(_))
    ));
}

#[test]
fn unsupported_version_is_rejected() {
    // Property: only the known format version is accepted.
    let message = rejection(r#"{"version":2,"groups":[]}"#);

    assert!(message.starts_with("version"), "{message}");
}

#[test]
fn empty_ids_are_rejected_with_a_path() {
    // Property: an empty id is reported at its location.
    let item = format!(
        r#"{{"id":"","label":"i","sides":[{SIDE}],"axes":[{{"id":"a","label":"a","domain":"unit"}}]}}"#
    );
    let message = rejection(&layout_with_item(&item));

    assert!(message.contains("groups[0].items[0].id"), "{message}");
    assert!(message.contains("empty"), "{message}");
}

#[test]
fn duplicate_ids_are_rejected() {
    // Property: ids must be unique among siblings, and item ids across the
    // whole layout.
    let axis = r#"{"id":"x","label":"x","domain":"unit"}"#;

    let dup_axes = format!(r#"{{"id":"i","label":"i","sides":[{SIDE}],"axes":[{axis},{axis}]}}"#);
    let message = rejection(&layout_with_item(&dup_axes));
    assert!(
        message.contains("groups[0].items[0].axes: duplicate id \"x\""),
        "{message}"
    );

    let dup_sides = format!(r#"{{"id":"i","label":"i","sides":[{SIDE},{SIDE}],"axes":[{axis}]}}"#);
    assert!(rejection(&layout_with_item(&dup_sides)).contains("sides: duplicate id"));

    let item = format!(r#"{{"id":"i","label":"i","sides":[{SIDE}],"axes":[{axis}]}}"#);
    assert!(rejection(&layout_with_item(&format!("{item},{item}"))).contains("duplicate item id"));

    // The same item id in two different groups is still a duplicate.
    let two_groups = format!(
        r#"{{"version":1,"groups":[{{"id":"a","label":"a","items":[{item}]}},{{"id":"b","label":"b","items":[{item}]}}]}}"#
    );
    assert!(rejection(&two_groups).contains("duplicate item id"));

    let same_group = r#"{"version":1,"groups":[{"id":"a","label":"a"},{"id":"a","label":"a"}]}"#;
    assert!(rejection(same_group).contains("groups: duplicate id"));

    let action = format!(
        r#"{{"id":"i","label":"i","sides":[{SIDE}],"axes":[{{"id":"x","label":"x","domain":"signed","centerable":true}}],"actions":[{{"kind":"recenter"}},{{"kind":"recenter"}}]}}"#
    );
    assert!(rejection(&layout_with_item(&action)).contains("actions: duplicate action"));
}

#[test]
fn item_needs_a_side_and_an_axis() {
    // Property: an item without sides or without axes is invalid.
    let axis = r#"{"id":"x","label":"x","domain":"unit"}"#;
    let no_sides = format!(r#"{{"id":"i","label":"i","axes":[{axis}]}}"#);
    let no_axes = format!(r#"{{"id":"i","label":"i","sides":[{SIDE}]}}"#);

    assert!(rejection(&layout_with_item(&no_sides)).contains("items[0].sides"));
    assert!(rejection(&layout_with_item(&no_axes)).contains("items[0].axes"));
}

#[test]
fn gaze_view_needs_signed_x_and_y() {
    // Property: gazeView requires signed axes named x and y.
    let only_x = format!(
        r#"{{"id":"i","label":"i","gazeView":true,"sides":[{SIDE}],"axes":[{{"id":"x","label":"x","domain":"signed"}}]}}"#
    );
    assert!(rejection(&layout_with_item(&only_x)).contains("gazeView"));

    let unit_y = format!(
        r#"{{"id":"i","label":"i","gazeView":true,"sides":[{SIDE}],"axes":[{{"id":"x","label":"x","domain":"signed"}},{{"id":"y","label":"y","domain":"unit"}}]}}"#
    );
    assert!(rejection(&layout_with_item(&unit_y)).contains("gazeView"));
}

#[test]
fn only_the_eyelid_widen_can_be_derived() {
    // Property: the embedded eyelid's widen is derived, other axes aren't and leave
    // the flag out of the JSON, and a derived axis the engine can't work out is
    // rejected.
    let layout = Layout::embedded();
    let eyelid = layout.item("eyelid").expect("eyelid");
    assert!(eyelid.axis("widen").expect("widen").derived);
    assert!(!eyelid.axis("openness").expect("openness").derived);

    let json = serde_json::to_value(eyelid).expect("json");
    assert_eq!(json["axes"][0].get("derived"), None);
    assert_eq!(json["axes"][1]["derived"], true);

    let item = |id: &str, axes: &str| {
        layout_with_item(&format!(
            r#"{{"id":"{id}","label":"i","sides":[{SIDE}],"axes":[{axes}]}}"#
        ))
    };
    let openness = r#"{"id":"openness","label":"o","domain":"unit"}"#;
    let widen = |domain: &str| {
        format!(r#"{{"id":"widen","label":"w","domain":"{domain}","derived":true}}"#)
    };

    Layout::parse(&item("eyelid", &format!("{openness},{}", widen("unit")))).expect("valid");
    for bad in [
        item("mouth", &format!("{openness},{}", widen("unit"))),
        item("eyelid", &format!("{openness},{}", widen("signed"))),
        item("eyelid", &widen("unit")),
        item(
            "eyelid",
            r#"{"id":"openness","label":"o","domain":"unit","derived":true}"#,
        ),
    ] {
        assert!(rejection(&bad).contains("derived"), "{bad}");
    }
}

#[test]
fn lr_sync_needs_exactly_two_sides() {
    // Property: lrSync with one side is invalid.
    let item = format!(
        r#"{{"id":"i","label":"i","lrSync":true,"sides":[{SIDE}],"axes":[{{"id":"x","label":"x","domain":"unit"}}]}}"#
    );

    assert!(rejection(&layout_with_item(&item)).contains("lrSync"));
}

#[test]
fn center_actions_need_a_centerable_axis() {
    // Property: recenter and look-around need a centerable axis; the eyelid and
    // expression methods do not.
    let build = |action: &str| {
        layout_with_item(&format!(
            r#"{{"id":"i","label":"i","sides":[{SIDE}],"axes":[{{"id":"x","label":"x","domain":"signed"}}],"actions":[{action}]}}"#
        ))
    };

    assert!(rejection(&build(r#"{"kind":"recenter"}"#)).contains("centerable"));
    assert!(
        rejection(&build(r#"{"kind":"autoCalibrate","method":"lookAround"}"#))
            .contains("centerable")
    );
    Layout::parse(&build(r#"{"kind":"autoCalibrate","method":"eyelid"}"#)).expect("valid");
    Layout::parse(&build(r#"{"kind":"autoCalibrate","method":"expression"}"#)).expect("valid");
}

#[test]
fn expression_action_is_parsed_in_camel_case() {
    // Property: the method names of the layout file are camelCase, expression included.
    let text = layout_with_item(&format!(
        r#"{{"id":"i","label":"i","sides":[{SIDE}],"axes":[{{"id":"a","label":"a","domain":"unit"}}],"actions":[{{"kind":"autoCalibrate","method":"expression"}}]}}"#
    ));
    let layout = Layout::parse(&text).expect("valid");

    assert_eq!(
        layout.item("i").expect("item").actions,
        [Action::AutoCalibrate {
            method: AutoMethod::Expression
        }]
    );
}

#[test]
fn embedded_item_ids_are_safe_in_a_route() {
    // Property: routes address an item by id, so an id never needs escaping.
    for item in Layout::embedded().items() {
        assert!(
            item.id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'),
            "{}",
            item.id
        );
    }
}
