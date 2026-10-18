use protocol::{
    Continuity, ReplayVerdict, ReplayWindow, SequenceFault, SequenceFaultKind, StreamContinuity,
};

// Checks the replay window against the txid sequence from the spec.
#[test]
fn replay_window_spec_cases() {
    use ReplayVerdict::{Drop, Duplicate, New};
    let mut window = ReplayWindow::new();

    // Each pair is a txid and the verdict expected at that point in the sequence:
    // duplicates inside the 64-entry window, jumps that slide it, and stale ids.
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

/// Expected `Fault` result for a stream.
fn fault(stream: u8, expected: u32, received: u32, kind: SequenceFaultKind) -> Continuity {
    Continuity::Fault(SequenceFault {
        stream,
        expected,
        received,
        kind,
    })
}

// Checks records are discarded until an epoch has been started.
#[test]
fn no_epoch_discards() {
    let mut c = StreamContinuity::new();
    assert_eq!(c.observe(0, 0, 0), Continuity::OtherEpoch);
}

// Checks the first record of a stream must be sequence 0, and faults do not advance it.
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

// Checks in-order acceptance, and gap versus stale classification.
#[test]
fn in_order_gap_and_stale() {
    let mut c = StreamContinuity::new();
    c.start_epoch(1);
    for seq in 0..4 {
        assert_eq!(c.observe(1, 1, seq), Continuity::Accept);
    }

    // Ahead of the expectation is a gap; behind it is stale. Neither advances it.
    assert_eq!(c.observe(1, 1, 6), fault(1, 4, 6, SequenceFaultKind::Gap));
    assert_eq!(c.observe(1, 1, 3), fault(1, 4, 3, SequenceFaultKind::Stale));
    assert_eq!(c.observe(1, 1, 0), fault(1, 4, 0, SequenceFaultKind::Stale));

    // The expected record still arrives normally afterwards.
    assert_eq!(c.observe(1, 1, 4), Continuity::Accept);
}

// Checks records from any epoch other than the accepted one are discarded.
#[test]
fn old_epoch_is_discarded() {
    let mut c = StreamContinuity::new();
    c.start_epoch(2);
    assert_eq!(c.observe(0, 2, 0), Continuity::Accept);

    // Records from older and newer epochs are discarded without side effects.
    assert_eq!(c.observe(0, 1, 1), Continuity::OtherEpoch);
    assert_eq!(c.observe(0, 3, 1), Continuity::OtherEpoch);

    assert_eq!(c.observe(0, 2, 1), Continuity::Accept);
}

// Checks each stream keeps its own expectation and invalid ids are reported.
#[test]
fn streams_are_independent() {
    let mut c = StreamContinuity::new();
    c.start_epoch(1);
    assert_eq!(c.observe(0, 1, 0), Continuity::Accept);
    assert_eq!(c.observe(0, 1, 1), Continuity::Accept);

    // Stream 1 starts correctly and stream 2 starts late, independently of stream 0.
    assert_eq!(c.observe(1, 1, 0), Continuity::Accept);
    assert_eq!(c.observe(2, 1, 1), fault(2, 0, 1, SequenceFaultKind::Gap));
    assert_eq!(c.observe(0, 1, 2), Continuity::Accept);

    // Stream ids past the last stream are invalid, not faults.
    assert_eq!(c.observe(3, 1, 0), Continuity::InvalidStream);
}

// Checks starting an epoch resets all per-stream expectations.
#[test]
fn start_epoch_resets() {
    let mut c = StreamContinuity::new();
    c.start_epoch(1);
    assert_eq!(c.observe(0, 1, 0), Continuity::Accept);

    // Starting a new epoch clears every stream's expectation.
    c.start_epoch(2);
    assert_eq!(c.epoch(), Some(2));
    assert_eq!(c.observe(0, 1, 1), Continuity::OtherEpoch);

    assert_eq!(c.observe(0, 2, 1), fault(0, 0, 1, SequenceFaultKind::Gap));
    assert_eq!(c.observe(0, 2, 0), Continuity::Accept);
}
