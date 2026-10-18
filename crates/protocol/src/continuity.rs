//! Per-stream epoch and sequence tracking for data records.

use crate::data::STREAM_COUNT;

/// Kind of sequence fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SequenceFaultKind {
    /// Records were skipped (or the first record was not sequence 0).
    Gap,

    /// Duplicate or reordered record.
    Stale,
}

/// A sequence discontinuity within the accepted epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SequenceFault {
    /// Stream that faulted.
    pub stream: u8,

    /// Sequence that was expected.
    pub expected: u32,

    /// Sequence that arrived.
    pub received: u32,

    /// Fault classification.
    pub kind: SequenceFaultKind,
}

/// Result of observing one record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Continuity {
    /// The record is next in order; the expectation advanced.
    Accept,

    /// The record is not from the accepted epoch (or none started); discard it.
    OtherEpoch,

    /// The stream id is not 0-2.
    InvalidStream,

    /// A discontinuity; the expectation is unchanged. The app restarts the epoch.
    Fault(SequenceFault),
}

/// Tracks the accepted epoch and the next expected sequence per stream.
#[derive(Clone, Debug, Default)]
pub struct StreamContinuity {
    epoch: Option<u16>,

    /// Next expected sequence per stream; `None` until the stream's first record.
    expected: [Option<u32>; STREAM_COUNT as usize],
}

impl StreamContinuity {
    /// Creates a tracker with no epoch started.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts accepting `epoch` and clears all per-stream expectations.
    pub fn start_epoch(&mut self, epoch: u16) {
        self.epoch = Some(epoch);
        self.expected = [None; STREAM_COUNT as usize];
    }

    /// The accepted epoch, if any.
    pub fn epoch(&self) -> Option<u16> {
        self.epoch
    }

    /// Classifies a record and advances the stream's expectation on `Accept`.
    pub fn observe(&mut self, stream_id: u8, epoch: u16, sequence: u32) -> Continuity {
        let Some(slot) = self.expected.get_mut(usize::from(stream_id)) else {
            return Continuity::InvalidStream;
        };

        // Records outside the accepted epoch never touch the expectation.
        if self.epoch != Some(epoch) {
            return Continuity::OtherEpoch;
        }

        let fault = |expected, kind| {
            Continuity::Fault(SequenceFault {
                stream: stream_id,
                expected,
                received: sequence,
                kind,
            })
        };

        // The first record must be 0. Afterwards, a sequence within half the u32
        // range ahead is a gap and anything else is stale, with wraparound.
        match *slot {
            None if sequence == 0 => {
                *slot = Some(1);
                Continuity::Accept
            }

            None => fault(0, SequenceFaultKind::Gap),

            Some(expected) if sequence == expected => {
                *slot = Some(expected.wrapping_add(1));
                Continuity::Accept
            }

            Some(expected) if sequence.wrapping_sub(expected) < 0x8000_0000 => {
                fault(expected, SequenceFaultKind::Gap)
            }

            Some(expected) => fault(expected, SequenceFaultKind::Stale),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Checks that sequence comparison wraps modulo 2^32 for accept, gap and stale.
    #[test]
    fn sequence_wraps_modulo_2_pow_32() {
        let mut c = StreamContinuity::new();
        c.start_epoch(1);
        c.expected[0] = Some(u32::MAX);

        // Accepting u32::MAX wraps the expectation to 0.
        assert_eq!(c.observe(0, 1, u32::MAX), Continuity::Accept);
        assert_eq!(c.observe(0, 1, 0), Continuity::Accept);
        assert_eq!(c.observe(0, 1, 1), Continuity::Accept);

        // Behind across the wrap is stale, ahead across the wrap is a gap.
        c.expected[1] = Some(2);
        assert_eq!(
            c.observe(1, 1, u32::MAX),
            Continuity::Fault(SequenceFault {
                stream: 1,
                expected: 2,
                received: u32::MAX,
                kind: SequenceFaultKind::Stale
            })
        );

        c.expected[2] = Some(u32::MAX);
        assert_eq!(
            c.observe(2, 1, 3),
            Continuity::Fault(SequenceFault {
                stream: 2,
                expected: u32::MAX,
                received: 3,
                kind: SequenceFaultKind::Gap
            })
        );
    }
}
