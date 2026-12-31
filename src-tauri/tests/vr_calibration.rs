//! The VR calibration's check dots, and the texts the headset shows.

use std::time::{Duration, Instant};

use lunatrack_lib::vr_calibration::check_points;
use lunatrack_lib::vr_text::{FADE_IN, FADE_OUT, GuideText, Row, Text, Texts, stack};
use serde_json::json;

#[test]
fn check_dots_are_spread_inside_the_reach() {
    // Property: for any seed, five dots inside ±22° by ±16°, at least 8° apart,
    // and different seeds give different dots.
    for seed in [1, 42, 0xdead_beef, u64::MAX] {
        let points = check_points(seed);

        assert_eq!(points.len(), 5);
        for (i, a) in points.iter().enumerate() {
            assert!(
                a.yaw_deg.abs() <= 22.0 && a.pitch_deg.abs() <= 16.0,
                "{a:?}"
            );

            for b in &points[i + 1..] {
                let apart = (a.yaw_deg - b.yaw_deg).hypot(a.pitch_deg - b.pitch_deg);
                assert!(apart >= 8.0, "{a:?} {b:?}");
            }
        }
    }

    assert_ne!(check_points(1), check_points(2));
}

#[test]
fn a_text_arrives_as_the_frontend_draws_it() {
    // Property: the frontend's JSON makes a picture in the asked color, as high in degrees
    // as its shape says.
    let text: Text = serde_json::from_value(json!({
        "width": 4, "height": 2, "widthDeg": 8.0, "mask": "AAECA///AAA="
    }))
    .expect("a good text");
    let image = text.image([1, 2, 3]);

    assert_eq!((text.width_deg(), text.height_deg()), (8.0, 4.0));
    assert_eq!((image.width, image.height), (4, 2));
    assert_eq!(image.rgba[..8], [1, 2, 3, 0, 1, 2, 3, 1]);

    let guide: GuideText = serde_json::from_value(json!({
        "cards": [{
            "title": { "width": 1, "height": 1, "widthDeg": 1.0, "mask": "/w==" },
            "lines": [{ "width": 1, "height": 1, "widthDeg": 1.0, "mask": "/w==" }]
        }],
        "prompt": { "width": 1, "height": 1, "widthDeg": 1.0, "mask": "/w==" }
    }))
    .expect("a good guide");
    assert_eq!(guide.cards[0].lines.len(), 1);
}

#[test]
fn a_broken_text_is_refused() {
    // Property: a picture that doesn't fill its size, isn't base64, is empty or huge, or
    // has no usable width never reaches SteamVR.
    let refused = [
        json!({ "width": 2, "height": 2, "widthDeg": 1.0, "mask": "/w==" }),
        json!({ "width": 1, "height": 1, "widthDeg": 1.0, "mask": "?" }),
        json!({ "width": 0, "height": 1, "widthDeg": 1.0, "mask": "" }),
        json!({ "width": 1_000_000, "height": 1, "widthDeg": 1.0, "mask": "/w==" }),
        json!({ "width": 1, "height": 1, "widthDeg": 0.0, "mask": "/w==" }),
        json!({ "width": 1, "height": 1, "widthDeg": 1e9, "mask": "/w==" }),
    ];

    for text in refused {
        assert!(
            serde_json::from_value::<Text>(text.clone()).is_err(),
            "{text}"
        );
    }
}

#[test]
fn rows_stack_around_the_center_without_overlap() {
    // Property: rows go from top to bottom with their gaps between them, and the whole is
    // centered; the first row's gap doesn't move it.
    let pitches = stack(&[(4.0, 9.0), (2.0, 1.0), (2.0, 0.0)], 10.0);

    assert_eq!(pitches, [12.5, 8.5, 6.5]);
    assert!(stack(&[], 0.0).is_empty());
}

fn row(id: &str) -> Row {
    Row {
        id: id.to_owned(),
        pitch_deg: 0.0,
        width_deg: 10.0,
    }
}

/// What `texts` changes at `now`: each text's id with its opacity, `None` once it is gone.
fn drawn(texts: &mut Texts, now: Instant) -> Vec<(String, Option<f32>)> {
    let mut changes = Vec::new();

    texts
        .draw(now, |row, alpha| {
            changes.push((row.id.clone(), alpha));
            Ok::<_, ()>(())
        })
        .expect("nothing fails");

    changes
}

#[test]
fn a_text_fades_in_and_then_costs_nothing() {
    // Property: a new text grows steadily more opaque up to 1, is drawn there once, and
    // then not again.
    let mut texts = Texts::default();
    let start = Instant::now();
    texts.change(&[row("a")], start, Duration::ZERO);

    let mut last = 0.0;
    for tenth in 1..=10 {
        let changes = drawn(&mut texts, start + FADE_IN * tenth / 10);
        let [(_, Some(alpha))] = changes[..] else {
            panic!("one text shows: {changes:?}");
        };

        assert!(alpha > last && alpha <= 1.0, "{alpha} after {last}");
        last = alpha;
    }

    assert_eq!(last, 1.0);
    assert!(!texts.moving());
    assert!(drawn(&mut texts, start + FADE_IN * 2).is_empty());
}

#[test]
fn a_text_comes_in_once_the_last_one_has_gone() {
    // Property: while the old text fades the new one isn't drawn; the old one is hidden at
    // the end, and a text in both stays as it is.
    let mut texts = Texts::default();
    let start = Instant::now();
    texts.change(&[row("old"), row("both")], start, Duration::ZERO);
    drawn(&mut texts, start + FADE_IN);

    let change = start + FADE_IN * 2;
    texts.change(&[row("both"), row("new")], change, FADE_OUT);

    let changes = drawn(&mut texts, change + FADE_OUT / 2);
    let [(id, Some(alpha))] = &changes[..] else {
        panic!("only the old text changes: {changes:?}");
    };
    assert!(id == "old" && (0.0..1.0).contains(alpha), "{id} {alpha}");

    let gone = drawn(&mut texts, change + FADE_OUT);
    assert_eq!(gone, [("old".to_owned(), None)]);

    let there = drawn(&mut texts, change + FADE_OUT + FADE_IN);
    assert_eq!(there, [("new".to_owned(), Some(1.0))]);
    assert!(!texts.moving());
}

#[test]
fn a_failed_text_is_drawn_again() {
    // Property: an error is reported and loses nothing, neither the last step in nor the
    // hiding of a text that is gone.
    let mut texts = Texts::default();
    let start = Instant::now();
    texts.change(&[row("a")], start, Duration::ZERO);

    let shown = start + FADE_IN;
    assert_eq!(texts.draw(shown, |_, _| Err("lost")), Err("lost"));
    assert_eq!(drawn(&mut texts, shown), [("a".to_owned(), Some(1.0))]);

    texts.change(&[], shown, Duration::ZERO);
    assert_eq!(
        texts.draw(shown + FADE_OUT, |_, _| Err("lost")),
        Err("lost")
    );
    assert_eq!(
        drawn(&mut texts, shown + FADE_OUT),
        [("a".to_owned(), None)]
    );
}
