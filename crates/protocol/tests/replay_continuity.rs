use protocol::{
    Continuity, ReplayVerdict, ReplayWindow, SequenceFault, SequenceFaultKind, StreamContinuity,
};

#[test]
fn replay_window_spec_cases() {
    use ReplayVerdict::{Drop, Duplicate, New};
    let mut window = ReplayWindow::new();
    let cases = [
        (0, Drop),
        (1, New),
        (3, New),
        (3, Duplicate),
        (2, New),
        (2, Duplicate),
        (70, New),
        (7, New),
        (6, Drop),
        (70, Duplicate),
        (200, New),
        (137, New),
        (136, Drop),
    ];
    for (txid, verdict) in cases {
        assert_eq!(window.check(txid), verdict, "txid {txid}");
    }
}

fn fault(stream: u8, expected: u32, received: u32, kind: SequenceFaultKind) -> Continuity {
    Continuity::Fault(SequenceFault {
        stream,
        expected,
        received,
        kind,
    })
}

#[test]
fn no_epoch_discards() {
    let mut c = StreamContinuity::new();
    assert_eq!(c.observe(0, 0, 0), Continuity::OtherEpoch);
}

#[test]
fn first_record_must_be_zero() {
    let mut c = StreamContinuity::new();
    c.start_epoch(5);
    assert_eq!(c.observe(0, 5, 1), fault(0, 0, 1, SequenceFaultKind::Gap));
    assert_eq!(
        c.observe(0, 5, 0x9000_0000),
        fault(0, 0, 0x9000_0000, SequenceFaultKind::Gap)
    );
    // Faults do not advance the expectation.
    assert_eq!(c.observe(0, 5, 0), Continuity::Accept);
}

#[test]
fn in_order_gap_and_stale() {
    let mut c = StreamContinuity::new();
    c.start_epoch(1);
    for seq in 0..4 {
        assert_eq!(c.observe(1, 1, seq), Continuity::Accept);
    }
    assert_eq!(c.observe(1, 1, 6), fault(1, 4, 6, SequenceFaultKind::Gap));
    assert_eq!(c.observe(1, 1, 3), fault(1, 4, 3, SequenceFaultKind::Stale));
    assert_eq!(c.observe(1, 1, 0), fault(1, 4, 0, SequenceFaultKind::Stale));
    assert_eq!(c.observe(1, 1, 4), Continuity::Accept);
}

#[test]
fn old_epoch_is_discarded() {
    let mut c = StreamContinuity::new();
    c.start_epoch(2);
    assert_eq!(c.observe(0, 2, 0), Continuity::Accept);
    assert_eq!(c.observe(0, 1, 1), Continuity::OtherEpoch);
    assert_eq!(c.observe(0, 3, 1), Continuity::OtherEpoch);
    assert_eq!(c.observe(0, 2, 1), Continuity::Accept);
}

#[test]
fn streams_are_independent() {
    let mut c = StreamContinuity::new();
    c.start_epoch(1);
    assert_eq!(c.observe(0, 1, 0), Continuity::Accept);
    assert_eq!(c.observe(0, 1, 1), Continuity::Accept);
    assert_eq!(c.observe(1, 1, 0), Continuity::Accept);
    assert_eq!(c.observe(2, 1, 1), fault(2, 0, 1, SequenceFaultKind::Gap));
    assert_eq!(c.observe(0, 1, 2), Continuity::Accept);
    assert_eq!(c.observe(3, 1, 0), Continuity::InvalidStream);
}

#[test]
fn start_epoch_resets() {
    let mut c = StreamContinuity::new();
    c.start_epoch(1);
    assert_eq!(c.observe(0, 1, 0), Continuity::Accept);
    c.start_epoch(2);
    assert_eq!(c.epoch(), Some(2));
    assert_eq!(c.observe(0, 1, 1), Continuity::OtherEpoch);
    assert_eq!(c.observe(0, 2, 1), fault(0, 0, 1, SequenceFaultKind::Gap));
    assert_eq!(c.observe(0, 2, 0), Continuity::Accept);
}
