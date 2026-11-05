//! The deterministic synthetic source.

use calib::{AxisKey, Domain, IdleSource, Layout, RawSource, SynthSource};

fn run(seed: u64, steps: usize) -> Vec<Vec<f32>> {
    let layout = Layout::embedded();
    let mut source = SynthSource::new(&layout, seed);

    (0..steps)
        .map(|k| {
            source
                .sample(k as f64 / 60.0)
                .iter()
                .map(|(_, v)| v)
                .collect()
        })
        .collect()
}

#[test]
fn same_seed_gives_the_same_data() {
    // Property: the source is a pure function of seed and call times, and
    // different seeds differ.
    assert_eq!(run(7, 600), run(7, 600));
    assert_ne!(run(7, 600), run(8, 600));
}

#[test]
fn frames_cover_the_layout_within_the_domain() {
    // Property: every layout axis has a sample, inside its domain.
    let layout = Layout::embedded();
    let mut source = SynthSource::new(&layout, 1);

    for k in 0..3000 {
        let frame = source.sample(f64::from(k) / 60.0);

        let axes: usize = layout
            .items()
            .map(|item| item.sides.len() * item.axes.len())
            .sum();
        assert_eq!(frame.len(), axes);
        for item in layout.items() {
            for side in &item.sides {
                for axis in &item.axes {
                    let v = frame
                        .get(&AxisKey::new(&item.id, &side.id, &axis.id))
                        .expect("sample");
                    let (lo, hi) = axis.domain.range();

                    assert!(
                        v >= lo && v <= hi,
                        "{}/{}/{} = {v}",
                        item.id,
                        side.id,
                        axis.id
                    );
                }
            }
        }
    }
}

#[test]
fn gaze_is_biased_and_narrower_than_the_domain() {
    // Property: the gaze has a positive center bias and a span well below
    // +-1, so calibration has something to correct; the sides stay close.
    let layout = Layout::embedded();
    let mut source = SynthSource::new(&layout, 3);
    let left = AxisKey::new("gaze", "left", "x");
    let right = AxisKey::new("gaze", "right", "x");

    let (mut min, mut max, mut sum, mut worst_gap) = (f32::MAX, f32::MIN, 0.0, 0.0_f32);
    let n = 60 * 120;
    for k in 0..n {
        let frame = source.sample(k as f64 / 60.0);
        let (l, r) = (frame.get(&left).expect("l"), frame.get(&right).expect("r"));

        min = min.min(l);
        max = max.max(l);
        sum += l;
        worst_gap = worst_gap.max((l - r).abs());
    }

    assert!(max < 0.8 && min > -0.65, "span {min}..{max}");
    assert!(max - min > 0.5, "gaze barely moves: {min}..{max}");
    assert!(worst_gap < 0.08, "sides diverge by {worst_gap}");
    assert!(sum / n as f32 > 0.0, "no positive bias");
}

#[test]
fn eyelids_blink_together() {
    // Property: eyelids rest high, dip toward closed now and then, and both
    // sides dip at the same time.
    let layout = Layout::embedded();
    let mut source = SynthSource::new(&layout, 5);
    let left = AxisKey::new("eyelid", "left", "openness");
    let right = AxisKey::new("eyelid", "right", "openness");
    let domain = layout.item("eyelid").expect("eyelid").axes[0].domain;
    assert_eq!(domain, Domain::Unit);

    let (mut open, mut closed_left, mut closed_both) = (0, 0, 0);
    for k in 0..(60 * 60) {
        let frame = source.sample(k as f64 / 60.0);
        let (l, r) = (frame.get(&left).expect("l"), frame.get(&right).expect("r"));

        open += usize::from(l > 0.55);
        closed_left += usize::from(l < 0.3);
        closed_both += usize::from(l < 0.3 && r < 0.4);
    }

    assert!(open > 60 * 50, "eyes rarely open: {open}");
    assert!(closed_left > 10, "no blinks");
    assert_eq!(closed_left, closed_both);
}

#[test]
fn drain_defaults_to_one_sample_at_the_given_time() {
    // Property: a source that only implements `sample` works through `drain`,
    // and counts all its axes as provided.
    let layout = Layout::embedded();
    let mut source = SynthSource::new(&layout, 5);

    let drained = source.drain(1.5);

    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].0, 1.5);
    assert!(!drained[0].1.is_empty());
    assert!(source.active().is_none());
}

#[test]
fn idle_source_gives_nothing_and_marks_everything_inactive() {
    // Property: with no tracking running the engine gets no samples and an empty
    // mask, so no axis looks provided.
    let mut source = IdleSource::default();

    assert!(source.drain(1.0).is_empty());
    assert!(source.active().is_some_and(|mask| mask.is_empty()));
}
