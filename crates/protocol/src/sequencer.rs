//! Per-stream reorder and loss tracking for data records.
//!
//! The sequencer releases chunks in sequence order and reports skipped
//! sequences. It never decides what to do about a loss: dropping the affected
//! frame and requesting a capture restart belong to the caller.

use crate::data::{DataRecord, PAYLOAD_BYTES, STREAM_COUNT};

/// Sequence distances below this are "ahead" of the expectation; the rest are behind.
const AHEAD_LIMIT: u32 = 0x8000_0000;

/// Limits that decide when a missing sequence is declared lost.
///
/// Time is injected by the caller as milliseconds from any monotonic origin.
#[derive(Clone, Copy, Debug)]
pub struct SequencerConfig {
    /// A missing sequence is declared lost once this many newer records of the
    /// same stream are held.
    pub max_held: usize,

    /// A missing sequence is also declared lost once the oldest held record has
    /// waited this long.
    pub max_wait_ms: u64,
}

impl Default for SequencerConfig {
    /// 8 held records or 20 ms.
    fn default() -> Self {
        Self {
            max_held: 8,
            max_wait_ms: 20,
        }
    }
}

/// Result of offering one record to the sequencer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushOutcome {
    /// Released immediately or held for reordering.
    Accepted,

    /// Not from the accepted epoch, or no epoch started. Discard.
    OtherEpoch,

    /// The same sequence is already held.
    Duplicate,

    /// Older than the next expected sequence: already released, or it arrived
    /// after its gap was declared lost. Discard.
    Stale,
}

/// Something the sequencer releases, in stream order.
#[derive(Debug, PartialEq, Eq)]
pub enum SequencerEvent {
    /// The next in-order chunk of `stream`.
    Chunk {
        /// Stream the chunk belongs to.
        stream: u8,

        /// Sequence number of the chunk.
        sequence: u32,

        /// The record's payload.
        payload: Box<[u8; PAYLOAD_BYTES]>,
    },

    /// `count` sequences starting at `first` were skipped on `stream`.
    ///
    /// Emitted immediately before the chunk that follows the gap.
    Lost {
        /// Stream that lost records.
        stream: u8,

        /// First skipped sequence.
        first: u32,

        /// Number of skipped sequences.
        count: u32,
    },
}

/// Counters for one stream.
///
/// They persist across epochs: [`Sequencer::start_epoch`] does not reset them,
/// so they are session totals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SequencerStats {
    /// Chunks released.
    pub released: u64,

    /// Sequences declared lost.
    pub lost: u64,

    /// Records rejected as already held.
    pub duplicates: u64,

    /// Records rejected as older than the expectation.
    pub stale: u64,

    /// Chunks that arrived ahead of order and were released once their gap
    /// filled. Chunks released after a loss are not counted.
    pub reordered: u64,

    /// Records rejected for a wrong or missing epoch.
    pub other_epoch: u64,
}

/// A record held until the sequences before it arrive or are declared lost.
#[derive(Debug)]
struct Held {
    sequence: u32,
    arrived_ms: u64,
    payload: Box<[u8; PAYLOAD_BYTES]>,
}

/// Reorder state of one stream.
#[derive(Debug, Default)]
struct StreamState {
    /// Next sequence to release.
    expected: u32,

    /// Records ahead of `expected`, in arrival order.
    held: Vec<Held>,

    stats: SequencerStats,
}

impl StreamState {
    /// Forgets the position and held records; the counters stay.
    fn reset(&mut self) {
        self.expected = 0;
        self.held.clear();
    }

    /// Releases the held records that follow `expected` consecutively.
    fn drain(&mut self, stream: u8, reordered: bool, events: &mut Vec<SequencerEvent>) {
        while let Some(index) = self
            .held
            .iter()
            .position(|held| held.sequence == self.expected)
        {
            let held = self.held.swap_remove(index);

            events.push(SequencerEvent::Chunk {
                stream,
                sequence: held.sequence,
                payload: held.payload,
            });

            self.expected = self.expected.wrapping_add(1);
            self.stats.released += 1;
            if reordered {
                self.stats.reordered += 1;
            }
        }
    }

    /// Declares the gap before the lowest held sequence lost, then releases
    /// everything that follows consecutively. Does nothing if nothing is held.
    fn skip_gap(&mut self, stream: u8, events: &mut Vec<SequencerEvent>) {
        let expected = self.expected;

        // Held records are always ahead, so the smallest distance is the lowest sequence.
        let Some(count) = self
            .held
            .iter()
            .map(|held| held.sequence.wrapping_sub(expected))
            .min()
        else {
            return;
        };

        events.push(SequencerEvent::Lost {
            stream,
            first: expected,
            count,
        });

        self.expected = expected.wrapping_add(count);
        self.stats.lost += u64::from(count);

        // The gap was not filled, so these releases are not reorderings.
        self.drain(stream, false, events);
    }
}

/// Reorders and loss-detects the data records of the three streams.
///
/// A single missing, duplicated or reordered record never needs a capture
/// restart: the sequencer reports the loss and carries on with the next
/// sequence.
#[derive(Debug)]
pub struct Sequencer {
    config: SequencerConfig,
    epoch: Option<u16>,
    streams: [StreamState; STREAM_COUNT as usize],
}

impl Sequencer {
    /// Creates a sequencer with no epoch started.
    pub fn new(config: SequencerConfig) -> Self {
        Self {
            config,
            epoch: None,
            streams: Default::default(),
        }
    }

    /// Accepts `epoch` and clears every stream.
    ///
    /// Each stream's next expected sequence is 0. Held records are dropped
    /// without events; the counters are kept.
    pub fn start_epoch(&mut self, epoch: u16) {
        self.epoch = Some(epoch);

        for state in &mut self.streams {
            state.reset();
        }
    }

    /// Accepts no epoch: every record is [`PushOutcome::OtherEpoch`] until
    /// [`start_epoch`](Self::start_epoch). Held records are dropped.
    pub fn stop(&mut self) {
        self.epoch = None;

        for state in &mut self.streams {
            state.reset();
        }
    }

    /// The accepted epoch, if any.
    pub fn epoch(&self) -> Option<u16> {
        self.epoch
    }

    /// Offers one validated record.
    ///
    /// In-order data, and anything it unblocks, is appended to `events` in
    /// order.
    pub fn push(
        &mut self,
        record: &DataRecord<'_>,
        now_ms: u64,
        events: &mut Vec<SequencerEvent>,
    ) -> PushOutcome {
        let stream = record.stream_id;

        // A stream id outside 0-2 cannot come from a parsed record; discard it uncounted.
        let Some(state) = self.streams.get_mut(usize::from(stream)) else {
            return PushOutcome::OtherEpoch;
        };

        // Records outside the accepted epoch never touch the stream.
        if self.epoch != Some(record.epoch) {
            state.stats.other_epoch += 1;
            return PushOutcome::OtherEpoch;
        }

        // Distance from the expectation, modulo 2^32.
        let distance = record.sequence.wrapping_sub(state.expected);

        // Behind the expectation: already released, or its gap was declared lost.
        if distance >= AHEAD_LIMIT {
            state.stats.stale += 1;
            return PushOutcome::Stale;
        }

        // In order: release it, then whatever it unblocks.
        if distance == 0 {
            events.push(SequencerEvent::Chunk {
                stream,
                sequence: record.sequence,
                payload: Box::new(*record.payload),
            });

            state.expected = state.expected.wrapping_add(1);
            state.stats.released += 1;
            state.drain(stream, true, events);

            return PushOutcome::Accepted;
        }

        // Ahead: hold it unless it is already held.
        if state
            .held
            .iter()
            .any(|held| held.sequence == record.sequence)
        {
            state.stats.duplicates += 1;
            return PushOutcome::Duplicate;
        }

        state.held.push(Held {
            sequence: record.sequence,
            arrived_ms: now_ms,
            payload: Box::new(*record.payload),
        });

        // Too many newer records are waiting: give up on the oldest gap, repeatedly.
        while state.held.len() > self.config.max_held {
            state.skip_gap(stream, events);
        }

        PushOutcome::Accepted
    }

    /// Releases held records whose gap has waited `max_wait_ms`.
    ///
    /// Call periodically; it is the only way a gap times out while no records
    /// arrive.
    pub fn poll(&mut self, now_ms: u64, events: &mut Vec<SequencerEvent>) {
        for (stream, state) in (0u8..).zip(self.streams.iter_mut()) {
            // Declaring a gap lost can leave newer records held, which may not have timed out yet.
            while let Some(oldest) = state.held.iter().map(|held| held.arrived_ms).min() {
                if now_ms.saturating_sub(oldest) < self.config.max_wait_ms {
                    break;
                }

                state.skip_gap(stream, events);
            }
        }
    }

    /// Counters for `stream`; the default (all zero) for an id outside 0-2.
    pub fn stats(&self, stream: u8) -> SequencerStats {
        self.streams
            .get(usize::from(stream))
            .map(|state| state.stats)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::encode_record;

    /// Pushes one record built from the given fields and returns the outcome.
    fn push(
        s: &mut Sequencer,
        stream: u8,
        sequence: u32,
        events: &mut Vec<SequencerEvent>,
    ) -> PushOutcome {
        let bytes = encode_record(stream, 1, sequence, &[0; PAYLOAD_BYTES]);
        let record = DataRecord::parse(&bytes).unwrap();

        s.push(&record, 0, events)
    }

    // Checks that sequence comparison wraps modulo 2^32: in order, held across the wrap, and stale.
    #[test]
    fn sequence_wraps_modulo_2_pow_32() {
        let mut s = Sequencer::new(SequencerConfig::default());
        s.start_epoch(1);
        s.streams[0].expected = u32::MAX - 1;
        let mut events = Vec::new();

        // u32::MAX - 1 is in order; 0 is ahead across the wrap and held.
        assert_eq!(
            push(&mut s, 0, u32::MAX - 1, &mut events),
            PushOutcome::Accepted
        );
        assert_eq!(push(&mut s, 0, 0, &mut events), PushOutcome::Accepted);
        assert_eq!(events.len(), 1);

        // The missing u32::MAX arrives and unblocks 0.
        assert_eq!(
            push(&mut s, 0, u32::MAX, &mut events),
            PushOutcome::Accepted
        );
        let sequences: Vec<u32> = events
            .iter()
            .filter_map(|event| match event {
                SequencerEvent::Chunk { sequence, .. } => Some(*sequence),
                SequencerEvent::Lost { .. } => None,
            })
            .collect();
        assert_eq!(sequences, [u32::MAX - 1, u32::MAX, 0]);

        // Behind across the wrap is stale.
        assert_eq!(
            push(&mut s, 0, u32::MAX - 1, &mut events),
            PushOutcome::Stale
        );
    }

    // Checks that a gap spanning the wrap is reported with the correct first and count.
    #[test]
    fn lost_gap_across_the_wrap() {
        let mut s = Sequencer::new(SequencerConfig {
            max_held: 0,
            max_wait_ms: 20,
        });
        s.start_epoch(1);
        s.streams[2].expected = u32::MAX;
        let mut events = Vec::new();

        // Sequence 2 is three ahead of u32::MAX; with no holding allowed the gap is lost at once.
        assert_eq!(push(&mut s, 2, 2, &mut events), PushOutcome::Accepted);

        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0],
            SequencerEvent::Lost {
                stream: 2,
                first: u32::MAX,
                count: 3,
            }
        );
        assert!(matches!(
            events[1],
            SequencerEvent::Chunk { sequence: 2, .. }
        ));
    }
}
