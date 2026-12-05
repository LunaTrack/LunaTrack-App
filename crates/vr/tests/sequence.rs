//! The dot choreography: glide, ring closing, capture.

use vr::Angles;
use vr::sequence::{GLIDE_RATE_HZ, Look, Phase, Sequence, Timing};

fn timing() -> Timing {
    Timing {
        move_s: 1.0,
        close_s: 2.0,
        capture_s: 1.0,
        glide_factor: 0.12,
        trail_factor: 0.05,
    }
}

fn sequence() -> Sequence {
    Sequence::new(
        vec![Angles::new(10.0, 0.0), Angles::new(10.0, -10.0)],
        Angles::new(0.0, 0.0),
        timing(),
        Look {
            dot_deg: 1.0,
            ring_start_deg: 5.0,
        },
    )
}

#[test]
fn the_glide_is_the_stepped_formula() {
    // Property: the glide matches `current += (target - current) * factor` stepped
    // at the reference rate, frame for frame.
    let timing = timing();
    let mut current = 0.0_f32;

    for frame in 1..=45 {
        current += (1.0 - current) * timing.glide_factor;

        let t = frame as f32 / GLIDE_RATE_HZ;
        assert!(
            (timing.glide_share(t) - current).abs() < 1e-5,
            "frame {frame}"
        );
    }
}

#[test]
fn the_dot_starts_fast_and_settles() {
    // Property: the dot leaves the last point, covers most of the way early, slows
    // down, and is on the point once the ring has closed.
    let s = sequence();
    let yaw = |t: f32| s.frame(t).at.yaw_deg;

    assert_eq!(yaw(0.0), 0.0);
    assert!(yaw(0.1) > 6.0, "{}", yaw(0.1));
    assert!(yaw(0.1) - yaw(0.0) > yaw(0.2) - yaw(0.1));
    assert!((yaw(0.5) - 10.0).abs() < 0.05, "{}", yaw(0.5));
    assert!((yaw(3.0) - 10.0).abs() < 1e-4);

    // The second point comes from the first.
    assert!((s.frame(4.0).at.pitch_deg).abs() < 1e-4);
    assert!(s.frame(4.1).at.pitch_deg < -6.0);
}

#[test]
fn the_default_glide_arrives_in_its_time() {
    // Property: with the defaults, less than 0.5% of the way is left when Move ends.
    let timing = Timing::default();

    assert!(timing.glide_share(timing.move_s) > 0.995);
}

#[test]
fn the_trail_grows_then_shrinks_away() {
    // Property: the trail's end lags behind the dot, so the trail grows while the
    // dot rushes off, is still there when the dot has nearly stopped, and is gone
    // by the time samples are taken.
    let s = sequence();
    let length = |t: f32| {
        let frame = s.frame(t);

        (frame.at.yaw_deg - frame.tail.yaw_deg).abs()
    };

    assert_eq!(length(0.0), 0.0);
    assert!(length(0.1) > 3.0, "{}", length(0.1));
    assert!(
        length(0.5) > 0.5 && length(0.5) < length(0.1),
        "{}",
        length(0.5)
    );
    assert!(length(3.0) < 0.01, "{}", length(3.0));
}

#[test]
fn the_ring_shrinks_from_the_start_of_the_move() {
    // Property: the ring appears with the move, around the moving dot, and shrinks
    // steadily to the dot's size over the move and the close together.
    let s = sequence();

    assert_eq!(s.frame(0.0).ring_deg, Some(5.0));
    assert_eq!(s.frame(0.0).phase, Phase::Move);
    assert_eq!(s.frame(1.5).ring_deg, Some(3.0));
    assert_eq!(s.frame(1.5).phase, Phase::Close);
    assert!((s.frame(2.999).ring_deg.expect("ring") - 1.0).abs() < 0.01);
}

#[test]
fn capture_follows_the_closed_ring() {
    // Property: samples are taken after the ring closes, and then the next point begins.
    let s = sequence();
    let capture = s.frame(3.5);

    assert_eq!(capture.phase, Phase::Capture);
    assert_eq!(capture.index, 0);
    assert_eq!(capture.ring_deg, None);
    assert!((capture.progress - 0.5).abs() < 1e-4);

    assert_eq!(s.frame(4.0).index, 1);
    assert_eq!(s.frame(4.0).phase, Phase::Move);
}

#[test]
fn it_ends_on_the_last_point() {
    // Property: past the end the dot rests on the last point and nothing is captured.
    let s = sequence();
    let end = s.frame(s.duration_s() + 1.0);

    assert_eq!(s.duration_s(), 8.0);
    assert_eq!(end.phase, Phase::Done);
    assert_eq!(end.index, 1);
    assert_eq!(end.at, Angles::new(10.0, -10.0));
}

#[test]
fn an_empty_sequence_is_done() {
    // Property: no points means nothing to do, at any time.
    let s = Sequence::new(
        Vec::new(),
        Angles::default(),
        Timing::default(),
        Look::default(),
    );

    assert_eq!(s.frame(0.0).phase, Phase::Done);
    assert_eq!(s.duration_s(), 0.0);
}

#[test]
fn the_sweep_spirals_out_circles_and_comes_back() {
    // Property: the sweep starts and ends in the middle, reaches its full size in
    // between on both axes, and stays inside it.
    use vr::sequence::Sweep;

    let sweep = Sweep::new(Angles::new(30.0, 20.0), 20.0);
    let points: Vec<Angles> = (0..=2000).map(|k| sweep.at(k as f32 / 100.0)).collect();
    let max = |f: fn(&Angles) -> f32| points.iter().map(f).fold(0.0, f32::max);

    assert_eq!(sweep.at(0.0), Angles::new(0.0, 0.0));
    assert!(sweep.at(20.0).yaw_deg.abs() < 1e-3 && sweep.at(20.0).pitch_deg.abs() < 1e-3);
    assert!(max(|a| a.yaw_deg.abs()) > 29.9 && max(|a| a.yaw_deg.abs()) <= 30.0);
    assert!(max(|a| a.pitch_deg.abs()) > 19.9 && max(|a| a.pitch_deg.abs()) <= 20.0);
    assert_eq!(sweep.frame(10.0).phase, Phase::Capture);
    assert_eq!(sweep.frame(20.0).phase, Phase::Done);
    assert_ne!(sweep.frame(10.0).tail, sweep.frame(10.0).at);
}
