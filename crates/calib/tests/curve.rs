//! Monotone cubic curves, point normalisation and presets.

use calib::curve::MIN_POINT_GAP;
use calib::{Domain, MonotoneCubic, Point, normalize_points, presets, symmetrize_points};

fn pts(list: &[(f32, f32)]) -> Vec<Point> {
    list.iter().map(|&(x, y)| Point::new(x, y)).collect()
}

#[test]
fn curve_passes_through_its_points() {
    // Property: the interpolant reproduces every control point.
    let points = pts(&[
        (-1.0, -1.0),
        (-0.3, -0.1),
        (0.0, 0.0),
        (0.5, 0.9),
        (1.0, 1.0),
    ]);
    let curve = MonotoneCubic::new(&points);

    for p in &points {
        assert!((curve.eval(p.x) - p.y).abs() < 1e-5, "at {}", p.x);
    }
}

#[test]
fn curve_is_monotone_for_monotone_data() {
    // Property: with non-decreasing control points the dense samples never
    // decrease (no overshoot), even for abrupt data.
    let points = pts(&[
        (0.0, 0.0),
        (0.1, 0.02),
        (0.15, 0.9),
        (0.6, 0.92),
        (0.61, 0.99),
        (1.0, 1.0),
    ]);
    let samples = MonotoneCubic::new(&points).sample(Domain::Unit, 2001);

    for pair in samples.windows(2) {
        assert!(pair[1].y >= pair[0].y - 1e-6, "dropped at x={}", pair[1].x);
    }
}

#[test]
fn curve_is_flat_beyond_its_ends() {
    // Property: outside the first and last x the value stays constant.
    let curve = MonotoneCubic::new(&pts(&[(-0.5, 0.2), (0.5, 0.7)]));

    assert_eq!(curve.eval(-1.0), 0.2);
    assert_eq!(curve.eval(-100.0), 0.2);
    assert_eq!(curve.eval(1.0), 0.7);
    assert_eq!(curve.eval(f32::NAN), 0.2);
}

#[test]
fn sample_covers_the_domain() {
    // Property: sampling spans exactly the domain and returns n points.
    let curve = MonotoneCubic::new(&pts(&[(0.0, 0.0), (1.0, 1.0)]));
    let samples = curve.sample(Domain::Signed, 5);

    assert_eq!(samples.len(), 5);
    assert_eq!(samples[0].x, -1.0);
    assert_eq!(samples[4].x, 1.0);
    assert_eq!(curve.sample(Domain::Unit, 0).len(), 2);
}

#[test]
fn normalize_clamps_sorts_and_thins() {
    // Property: points end up inside the domain, sorted, with the minimum gap.
    let raw = pts(&[
        (2.0, 3.0),
        (0.5, 0.5),
        (0.505, 0.9),
        (-1.0, -1.0),
        (f32::NAN, 0.0),
    ]);
    let points = normalize_points(&raw, Domain::Unit);

    assert!(
        points
            .iter()
            .all(|p| (0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y))
    );
    assert!(points.windows(2).all(|w| w[1].x - w[0].x >= MIN_POINT_GAP));
    assert_eq!(points, pts(&[(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)]));
}

#[test]
fn normalize_falls_back_to_linear() {
    // Property: fewer than two usable points give the linear curve, and
    // normalising twice changes nothing.
    assert_eq!(
        normalize_points(&pts(&[(0.3, 0.3)]), Domain::Signed),
        pts(&[(-1.0, -1.0), (1.0, 1.0)])
    );
    assert_eq!(
        normalize_points(&[], Domain::Unit),
        pts(&[(0.0, 0.0), (1.0, 1.0)])
    );

    let once = normalize_points(&pts(&[(0.3, 5.0), (0.3, 0.1), (0.9, 0.2)]), Domain::Unit);
    assert_eq!(normalize_points(&once, Domain::Unit), once);
}

#[test]
fn presets_are_valid_for_both_domains() {
    // Property: every preset is already normalised, has 3 to 7 points,
    // is monotone, and (signed) maps 0 to 0.
    for domain in [Domain::Unit, Domain::Signed] {
        let list = presets(domain);
        let ids: Vec<&str> = list.iter().map(|p| p.id.as_str()).collect();

        assert_eq!(ids, ["linear", "easeIn", "easeOut", "easeInOut"]);

        for preset in list {
            assert!((3..=7).contains(&preset.points.len()), "{}", preset.id);
            assert_eq!(
                normalize_points(&preset.points, domain),
                preset.points,
                "{}",
                preset.id
            );

            let curve = MonotoneCubic::new(&preset.points);
            let samples = curve.sample(domain, 401);
            assert!(
                samples.windows(2).all(|w| w[1].y >= w[0].y - 1e-6),
                "{}",
                preset.id
            );

            let (lo, hi) = domain.range();
            assert!((curve.eval(lo) - lo).abs() < 1e-6 && (curve.eval(hi) - hi).abs() < 1e-6);
            if domain == Domain::Signed {
                assert!(curve.eval(0.0).abs() < 1e-6, "{}", preset.id);
            }
        }
    }
}

#[test]
fn symmetrize_mirrors_the_right_half_through_the_origin() {
    // Property: the result is odd (f(-x) = -f(x)), passes through the
    // origin, keeps the right half as it was, and is idempotent.
    let points = vec![
        Point::new(-1.0, -0.2),
        Point::new(-0.4, -0.9),
        Point::new(0.3, 0.5),
        Point::new(1.0, 0.8),
    ];

    let symmetric = symmetrize_points(&points);

    assert_eq!(
        symmetric,
        vec![
            Point::new(-1.0, -0.8),
            Point::new(-0.3, -0.5),
            Point::new(0.0, 0.0),
            Point::new(0.3, 0.5),
            Point::new(1.0, 0.8),
        ]
    );
    assert_eq!(symmetrize_points(&symmetric), symmetric);
}

#[test]
fn symmetrize_uses_the_left_half_when_the_right_is_empty() {
    // Property: a curve with nothing right of 0 is mirrored from its left half.
    let symmetric = symmetrize_points(&[Point::new(-1.0, -0.6), Point::new(0.0, 0.0)]);

    assert_eq!(
        symmetric,
        vec![
            Point::new(-1.0, -0.6),
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.6)
        ]
    );
}
