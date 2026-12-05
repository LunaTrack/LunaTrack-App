//! The VR calibration's check dots.

use lunatrack_lib::vr_calibration::check_points;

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
