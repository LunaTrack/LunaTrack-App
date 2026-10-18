use protocol::data::PAYLOAD_BYTES;
use protocol::{
    DataRecord, PushOutcome, ReplayVerdict, ReplayWindow, Sequencer, SequencerConfig,
    SequencerEvent, SequencerStats, encode_record,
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

/// Simplified event for comparisons; chunk payloads are checked on conversion.
#[derive(Debug, PartialEq, Eq)]
enum Ev {
    Chunk(u8, u32),
    Lost(u8, u32, u32),
}

/// Test harness: a sequencer, an event buffer and a clock.
struct Rig {
    sequencer: Sequencer,
    events: Vec<SequencerEvent>,
    now_ms: u64,
}

impl Rig {
    /// Creates a rig with epoch 1 started.
    fn new(config: SequencerConfig) -> Self {
        let mut sequencer = Sequencer::new(config);
        sequencer.start_epoch(1);

        Self {
            sequencer,
            events: Vec::new(),
            now_ms: 0,
        }
    }

    /// Pushes a record of epoch 1 whose payload is filled with the sequence's low byte.
    fn push(&mut self, stream: u8, sequence: u32) -> PushOutcome {
        self.push_epoch(stream, 1, sequence)
    }

    /// Pushes a record of any epoch.
    fn push_epoch(&mut self, stream: u8, epoch: u16, sequence: u32) -> PushOutcome {
        let payload = [sequence as u8; PAYLOAD_BYTES];
        let bytes = encode_record(stream, epoch, sequence, &payload);
        let record = DataRecord::parse(&bytes).unwrap();

        self.sequencer.push(&record, self.now_ms, &mut self.events)
    }

    /// Advances the clock and polls.
    fn poll_at(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
        self.sequencer.poll(now_ms, &mut self.events);
    }

    /// Takes the events released so far.
    fn take(&mut self) -> Vec<Ev> {
        self.events
            .drain(..)
            .map(|event| match event {
                SequencerEvent::Chunk {
                    stream,
                    sequence,
                    payload,
                } => {
                    assert!(payload.iter().all(|&byte| byte == sequence as u8));
                    Ev::Chunk(stream, sequence)
                }

                SequencerEvent::Lost {
                    stream,
                    first,
                    count,
                } => Ev::Lost(stream, first, count),
            })
            .collect()
    }
}

// Checks records arriving in order are released immediately, one chunk each.
#[test]
fn in_order_release() {
    let mut rig = Rig::new(SequencerConfig::default());

    for sequence in 0..4 {
        assert_eq!(rig.push(0, sequence), PushOutcome::Accepted);
    }

    assert_eq!(
        rig.take(),
        [
            Ev::Chunk(0, 0),
            Ev::Chunk(0, 1),
            Ev::Chunk(0, 2),
            Ev::Chunk(0, 3)
        ]
    );
    assert_eq!(rig.sequencer.stats(0).released, 4);
}

// Checks every record is discarded until an epoch has been started.
#[test]
fn no_epoch_is_other_epoch() {
    let mut rig = Rig::new(SequencerConfig::default());
    let mut fresh = Sequencer::new(SequencerConfig::default());
    let bytes = encode_record(1, 1, 0, &[0; PAYLOAD_BYTES]);
    let record = DataRecord::parse(&bytes).unwrap();

    let outcome = fresh.push(&record, 0, &mut rig.events);

    assert_eq!(outcome, PushOutcome::OtherEpoch);
    assert_eq!(fresh.epoch(), None);
    assert!(rig.events.is_empty());
    assert_eq!(fresh.stats(1).other_epoch, 1);
}

// Checks records of an epoch other than the accepted one are discarded without side effects.
#[test]
fn other_epoch_is_discarded() {
    let mut rig = Rig::new(SequencerConfig::default());
    assert_eq!(rig.push(0, 0), PushOutcome::Accepted);

    let older = rig.push_epoch(0, 0, 1);
    let newer = rig.push_epoch(0, 2, 1);

    assert_eq!(older, PushOutcome::OtherEpoch);
    assert_eq!(newer, PushOutcome::OtherEpoch);
    assert_eq!(rig.sequencer.stats(0).other_epoch, 2);

    // The accepted epoch's next record still flows.
    assert_eq!(rig.push(0, 1), PushOutcome::Accepted);
    assert_eq!(rig.take(), [Ev::Chunk(0, 0), Ev::Chunk(0, 1)]);
}

// Checks a second copy of a held sequence is a duplicate and is not released twice.
#[test]
fn duplicate_of_held_record() {
    let mut rig = Rig::new(SequencerConfig::default());
    assert_eq!(rig.push(0, 2), PushOutcome::Accepted);

    let again = rig.push(0, 2);
    rig.push(0, 0);
    rig.push(0, 1);

    assert_eq!(again, PushOutcome::Duplicate);
    assert_eq!(rig.sequencer.stats(0).duplicates, 1);
    assert_eq!(
        rig.take(),
        [Ev::Chunk(0, 0), Ev::Chunk(0, 1), Ev::Chunk(0, 2)]
    );
}

// Checks records behind the expectation are stale: already released, or after a declared loss.
#[test]
fn behind_is_stale() {
    let mut rig = Rig::new(SequencerConfig {
        max_held: 0,
        max_wait_ms: 20,
    });
    rig.push(0, 0);
    rig.push(0, 1);

    // A copy of a released sequence is stale.
    let released = rig.push(0, 1);

    // Sequence 2 is lost by the jump to 3; its late arrival is stale as well.
    rig.push(0, 3);
    let late = rig.push(0, 2);

    assert_eq!(released, PushOutcome::Stale);
    assert_eq!(late, PushOutcome::Stale);
    assert_eq!(rig.sequencer.stats(0).stale, 2);
    assert_eq!(
        rig.take(),
        [
            Ev::Chunk(0, 0),
            Ev::Chunk(0, 1),
            Ev::Lost(0, 2, 1),
            Ev::Chunk(0, 3)
        ]
    );
}

// Checks a late record inside the window restores order without a loss.
#[test]
fn reorder_within_window() {
    let mut rig = Rig::new(SequencerConfig::default());

    rig.push(0, 0);
    rig.push(0, 2);
    assert_eq!(rig.take(), [Ev::Chunk(0, 0)]);

    rig.push(0, 1);

    assert_eq!(rig.take(), [Ev::Chunk(0, 1), Ev::Chunk(0, 2)]);
    assert_eq!(
        rig.sequencer.stats(0),
        SequencerStats {
            released: 3,
            reordered: 1,
            ..SequencerStats::default()
        }
    );
}

// Checks a missing sequence is declared lost once more than max_held newer records wait.
#[test]
fn loss_declared_by_held_limit() {
    let mut rig = Rig::new(SequencerConfig {
        max_held: 3,
        max_wait_ms: 1000,
    });
    rig.push(0, 0);
    rig.take();

    // Sequence 1 never arrives; 2..=4 fit within the limit and are held.
    for sequence in 2..=4 {
        rig.push(0, sequence);
    }
    assert!(rig.take().is_empty());

    // The fourth newer record exceeds the limit: Lost precedes the chunks that follow.
    rig.push(0, 5);

    assert_eq!(
        rig.take(),
        [
            Ev::Lost(0, 1, 1),
            Ev::Chunk(0, 2),
            Ev::Chunk(0, 3),
            Ev::Chunk(0, 4),
            Ev::Chunk(0, 5)
        ]
    );
    assert_eq!(rig.sequencer.stats(0).lost, 1);
    assert_eq!(rig.sequencer.stats(0).reordered, 0);
}

// Checks a missing sequence is declared lost by poll once the oldest held record has waited.
#[test]
fn loss_declared_by_poll_timeout() {
    let mut rig = Rig::new(SequencerConfig::default());
    rig.push(0, 0);
    rig.now_ms = 100;
    rig.push(0, 2);
    rig.take();

    // One millisecond short of the deadline nothing happens.
    rig.poll_at(119);
    assert!(rig.take().is_empty());

    rig.poll_at(120);

    assert_eq!(rig.take(), [Ev::Lost(0, 1, 1), Ev::Chunk(0, 2)]);
    assert_eq!(rig.push(0, 1), PushOutcome::Stale);
}

// Checks poll only gives up gaps whose own wait expired, keeping younger held records.
#[test]
fn poll_keeps_younger_gaps() {
    let mut rig = Rig::new(SequencerConfig::default());
    rig.push(0, 0);

    // Sequence 2 waits from t=0; sequence 5 (behind a second gap) waits from t=15.
    rig.push(0, 2);
    rig.now_ms = 15;
    rig.push(0, 5);
    rig.take();

    rig.poll_at(20);

    // Only the first gap has timed out; 5 is still held.
    assert_eq!(rig.take(), [Ev::Lost(0, 1, 1), Ev::Chunk(0, 2)]);

    rig.poll_at(35);
    assert_eq!(rig.take(), [Ev::Lost(0, 3, 2), Ev::Chunk(0, 5)]);
}

// Checks several separate gaps are each reported with their own first and count.
#[test]
fn multiple_gaps() {
    let mut rig = Rig::new(SequencerConfig::default());
    for sequence in [0, 3, 4, 8] {
        rig.push(0, sequence);
    }
    rig.take();

    rig.poll_at(1000);

    // The first poll pass drains both gaps because both held records timed out.
    assert_eq!(
        rig.take(),
        [
            Ev::Lost(0, 1, 2),
            Ev::Chunk(0, 3),
            Ev::Chunk(0, 4),
            Ev::Lost(0, 5, 3),
            Ev::Chunk(0, 8)
        ]
    );
    assert_eq!(rig.sequencer.stats(0).lost, 5);
}

// Checks a huge jump is a single gap with the real count, and later records follow it.
#[test]
fn large_jump() {
    let mut rig = Rig::new(SequencerConfig {
        max_held: 0,
        max_wait_ms: 20,
    });
    rig.push(0, 0);
    rig.take();

    rig.push(0, 1001);
    rig.push(0, 1002);

    assert_eq!(
        rig.take(),
        [Ev::Lost(0, 1, 1000), Ev::Chunk(0, 1001), Ev::Chunk(0, 1002)]
    );
    assert_eq!(rig.sequencer.stats(0).lost, 1000);
}

// Checks a distance of exactly 2^31 counts as behind, not as a gap.
#[test]
fn half_range_is_stale() {
    let mut rig = Rig::new(SequencerConfig::default());

    let outcome = rig.push(0, 0x8000_0000);

    assert_eq!(outcome, PushOutcome::Stale);
}

// Checks each stream keeps its own position, held records and counters.
#[test]
fn streams_are_independent() {
    let mut rig = Rig::new(SequencerConfig::default());

    rig.push(0, 0);
    rig.push(1, 1);
    rig.push(2, 0);
    rig.push(0, 1);
    rig.take();

    // Only stream 1 is waiting; stream 1's timeout does not touch the others.
    rig.poll_at(50);

    assert_eq!(rig.take(), [Ev::Lost(1, 0, 1), Ev::Chunk(1, 1)]);
    assert_eq!(rig.sequencer.stats(0).lost, 0);
    assert_eq!(rig.sequencer.stats(2).lost, 0);
    assert_eq!(rig.sequencer.stats(1).lost, 1);
}

// Checks start_epoch discards held records and restarts at sequence 0, keeping the counters.
#[test]
fn start_epoch_clears_held_data() {
    let mut rig = Rig::new(SequencerConfig::default());
    rig.push(0, 0);
    rig.push(0, 2);
    rig.take();

    rig.sequencer.start_epoch(2);

    // Old-epoch records are rejected; the held record never surfaces.
    assert_eq!(rig.push(0, 1), PushOutcome::OtherEpoch);
    rig.poll_at(1000);
    assert!(rig.take().is_empty());
    assert_eq!(rig.sequencer.epoch(), Some(2));

    // The new epoch begins at 0, and the counters carried over.
    assert_eq!(rig.push_epoch(0, 2, 0), PushOutcome::Accepted);
    assert_eq!(rig.take(), [Ev::Chunk(0, 0)]);
    assert_eq!(rig.sequencer.stats(0).released, 2);
}

// Checks stop() makes every record OtherEpoch and drops held records.
#[test]
fn stop_discards_everything() {
    let mut rig = Rig::new(SequencerConfig::default());
    rig.push(0, 0);
    rig.push(0, 2);
    rig.take();

    rig.sequencer.stop();

    assert_eq!(rig.sequencer.epoch(), None);
    assert_eq!(rig.push(0, 1), PushOutcome::OtherEpoch);
    rig.poll_at(1000);
    assert!(rig.take().is_empty());
}

// Checks an out-of-range stream id in stats yields the default counters.
#[test]
fn stats_for_unknown_stream_is_default() {
    let rig = Rig::new(SequencerConfig::default());

    assert_eq!(rig.sequencer.stats(3), SequencerStats::default());
    assert_eq!(rig.sequencer.stats(255), SequencerStats::default());
}

// Checks memory stays bounded: a stream of ever-further-ahead records never holds more than the limit.
#[test]
fn holding_is_bounded() {
    let mut rig = Rig::new(SequencerConfig {
        max_held: 4,
        max_wait_ms: 1_000_000,
    });
    rig.push(0, 0);
    rig.take();

    // Sequence 1 never arrives. Every record after it is held until the limit forces a skip,
    // so released + still-held always accounts for every record pushed.
    let mut chunks = 0;
    for sequence in 2..200 {
        rig.push(0, sequence);
        chunks += rig
            .take()
            .iter()
            .filter(|event| matches!(event, Ev::Chunk(..)))
            .count();

        // At most max_held records are ever waiting after a push returns.
        let held = (sequence - 1) as usize - chunks;
        assert!(held <= 4, "held {held} at sequence {sequence}");
    }
}
