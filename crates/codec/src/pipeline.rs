//! Receive pipeline: datagrams in, frames and loss notices out.
//!
//! The pipeline chains the protocol [`Sequencer`] (reorder and loss detection),
//! one [`StreamDecoder`] per camera and the [`LossMonitor`]. The application
//! only feeds it datagrams and timer ticks; it owns no socket and no clock.

use std::mem;

use protocol::data::STREAM_COUNT;
use protocol::{
    DataError, DataRecord, PushOutcome, Sequencer, SequencerConfig, SequencerEvent, SequencerStats,
};

use crate::decoder::{DecodeEvent, DiscardReason, Frame, StreamDecoder};
use crate::monitor::{LossMonitor, LossPolicy, RestartReason};

/// Number of camera streams.
const STREAMS: usize = STREAM_COUNT as usize;

/// Tunables of the whole pipeline.
#[derive(Clone, Copy, Debug, Default)]
pub struct PipelineConfig {
    /// Reorder buffer limits.
    pub sequencer: SequencerConfig,

    /// Sustained-loss thresholds.
    pub loss: LossPolicy,
}

/// Something the pipeline reports, in stream order per camera.
#[derive(Debug, PartialEq, Eq)]
pub enum PipelineEvent {
    /// A complete frame.
    Frame {
        /// Camera the frame came from.
        stream: u8,

        /// The reconstructed frame.
        frame: Frame,
    },

    /// A frame was dropped.
    FrameDiscarded {
        /// Camera the frame came from.
        stream: u8,

        /// Why it was dropped.
        reason: DiscardReason,
    },

    /// The sequencer gave up on records. Emitted before the discard it causes.
    ChunksLost {
        /// Camera that lost records.
        stream: u8,

        /// First skipped sequence.
        first: u32,

        /// Number of skipped sequences.
        count: u32,
    },
}

/// Counters of one stream.
///
/// Totals persist across epochs; the window counts follow the loss monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    /// Sequencer counters.
    pub sequencer: SequencerStats,

    /// Frames decoded.
    pub frames_decoded: u64,

    /// Frames discarded.
    pub frames_discarded: u64,

    /// Frames decoded inside the monitor window.
    pub window_decoded: u32,

    /// Frames discarded inside the monitor window.
    pub window_discarded: u32,
}

/// Frame totals of one stream.
#[derive(Clone, Copy, Debug, Default)]
struct Totals {
    decoded: u64,
    discarded: u64,
}

/// Datagrams to frames for the three cameras.
///
/// A malformed datagram changes no state. After [`stop`](Self::stop), or after
/// the pipeline asked for a restart, every record is dropped until the next
/// [`start_epoch`](Self::start_epoch).
#[derive(Debug)]
pub struct ReceivePipeline {
    sequencer: Sequencer,
    decoders: [StreamDecoder; STREAMS],
    monitor: LossMonitor,
    totals: [Totals; STREAMS],

    /// Reused buffers, so a datagram costs no allocation beyond its own chunk.
    sequencer_scratch: Vec<SequencerEvent>,
    decode_scratch: Vec<DecodeEvent>,
}

impl ReceivePipeline {
    /// Creates a stopped pipeline.
    pub fn new(config: PipelineConfig) -> Self {
        Self {
            sequencer: Sequencer::new(config.sequencer),
            decoders: std::array::from_fn(|_| StreamDecoder::new()),
            monitor: LossMonitor::new(config.loss),
            totals: [Totals::default(); STREAMS],
            sequencer_scratch: Vec::new(),
            decode_scratch: Vec::new(),
        }
    }

    /// `EPOCH_STARTED` received: accepts `epoch`, syncs every decoder at a
    /// frame start and arms the loss monitor at `now_ms`.
    pub fn start_epoch(&mut self, epoch: u16, now_ms: u64) {
        self.sequencer.start_epoch(epoch);

        for decoder in &mut self.decoders {
            decoder.reset();
        }

        self.monitor.start(now_ms);
    }

    /// Capture stopped or a restart was requested: drops every record until the
    /// next [`start_epoch`](Self::start_epoch) and never requests a restart.
    pub fn stop(&mut self) {
        self.sequencer.stop();
        self.monitor.stop();
    }

    /// The accepted epoch, if any.
    pub fn epoch(&self) -> Option<u16> {
        self.sequencer.epoch()
    }

    /// Handles one UDP datagram from the paired C5.
    ///
    /// Frames and loss notices are appended to `events`. A datagram that is not
    /// a valid record is an error and leaves the pipeline untouched.
    pub fn push_datagram(
        &mut self,
        datagram: &[u8],
        now_ms: u64,
        events: &mut Vec<PipelineEvent>,
    ) -> Result<PushOutcome, DataError> {
        let record = DataRecord::parse(datagram)?;

        // The scratch is moved out so `dispatch` can borrow the rest of `self`.
        let mut released = mem::take(&mut self.sequencer_scratch);
        released.clear();

        let outcome = self.sequencer.push(&record, now_ms, &mut released);
        self.dispatch(&mut released, now_ms, events);

        self.sequencer_scratch = released;

        Ok(outcome)
    }

    /// Periodic tick, every 5 to 10 ms.
    ///
    /// Gaps that timed out are released like pushed records, then the loss
    /// policy is checked. A restart request stops the pipeline, so it is
    /// returned once per epoch.
    pub fn poll(&mut self, now_ms: u64, events: &mut Vec<PipelineEvent>) -> Option<RestartReason> {
        let mut released = mem::take(&mut self.sequencer_scratch);
        released.clear();

        self.sequencer.poll(now_ms, &mut released);
        self.dispatch(&mut released, now_ms, events);

        self.sequencer_scratch = released;

        // Stopping here is what keeps the caller from being asked twice.
        let reason = self.monitor.check(now_ms);
        if reason.is_some() {
            self.stop();
        }

        reason
    }

    /// Counters of `stream`; all zero for an id outside 0-2.
    pub fn stats(&self, stream: u8) -> StreamStats {
        let Some(totals) = self.totals.get(usize::from(stream)) else {
            return StreamStats::default();
        };
        let (window_decoded, window_discarded) = self.monitor.window_counts(stream);

        StreamStats {
            sequencer: self.sequencer.stats(stream),
            frames_decoded: totals.decoded,
            frames_discarded: totals.discarded,
            window_decoded,
            window_discarded,
        }
    }

    /// Feeds sequencer output to the decoders and reports what they produce.
    fn dispatch(
        &mut self,
        released: &mut Vec<SequencerEvent>,
        now_ms: u64,
        events: &mut Vec<PipelineEvent>,
    ) {
        for item in released.drain(..) {
            let (stream, decoder) = match &item {
                SequencerEvent::Chunk { stream, .. } | SequencerEvent::Lost { stream, .. } => {
                    (*stream, self.decoders.get_mut(usize::from(*stream)))
                }
            };

            // The sequencer only knows streams 0-2, so this never skips.
            let Some(decoder) = decoder else {
                continue;
            };

            match item {
                SequencerEvent::Lost { first, count, .. } => {
                    // The notice comes first: it explains the discard that follows.
                    events.push(PipelineEvent::ChunksLost {
                        stream,
                        first,
                        count,
                    });
                    decoder.mark_loss(&mut self.decode_scratch);
                }
                SequencerEvent::Chunk { payload, .. } => {
                    decoder.push_chunk(&payload[..], &mut self.decode_scratch);
                }
            }

            self.report(stream, now_ms, events);
        }
    }

    /// Turns the decoder output in the scratch buffer into events and monitor input.
    fn report(&mut self, stream: u8, now_ms: u64, events: &mut Vec<PipelineEvent>) {
        let Some(totals) = self.totals.get_mut(usize::from(stream)) else {
            return;
        };

        for decoded in self.decode_scratch.drain(..) {
            match decoded {
                DecodeEvent::Frame(frame) => {
                    totals.decoded += 1;
                    self.monitor.frame_decoded(stream, now_ms);
                    events.push(PipelineEvent::Frame { stream, frame });
                }
                DecodeEvent::Discarded(reason) => {
                    totals.discarded += 1;
                    self.monitor.frame_discarded(stream, now_ms);
                    events.push(PipelineEvent::FrameDiscarded { stream, reason });
                }
            }
        }
    }
}
