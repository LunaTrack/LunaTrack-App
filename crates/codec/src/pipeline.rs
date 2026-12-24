//! Receive pipeline: datagrams in, frames and loss notices out.
//!
//! The work splits into two halves so that an application can run each camera
//! on its own worker thread while the crate itself stays free of threads:
//!
//! - [`ReceiveFront`] parses datagrams and runs the protocol [`Sequencer`]. It
//!   is shared by the three streams and stays on one thread.
//! - [`StreamPipeline`] decodes one camera and watches its loss. Each
//!   [`SequencerEvent`] carries its stream id, so the front's output is routed
//!   to the matching pipeline, which may live on another thread.
//!
//! [`ReceivePipeline`] composes one front and three stream pipelines on the
//! calling thread. The application only feeds it datagrams and timer ticks; it
//! owns no socket and no clock.

use std::mem;

use protocol::data::STREAM_COUNT;
use protocol::{
    DataError, DataRecord, PushOutcome, Sequencer, SequencerConfig, SequencerEvent, SequencerStats,
};

use crate::decoder::{DecodeEvent, DiscardReason, Frame, StreamDecoder};
use crate::model::CHUNK_BYTES;
use crate::monitor::{LossPolicy, RestartReason, StreamLossMonitor};

/// Number of camera streams.
const STREAMS: usize = STREAM_COUNT as usize;

/// Stream bits in one chunk.
const CHUNK_BITS: u64 = CHUNK_BYTES as u64 * 8;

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

    /// One or more frames were dropped.
    FrameDiscarded {
        /// Camera the frames came from.
        stream: u8,

        /// Why the first of them was dropped.
        reason: DiscardReason,

        /// Estimated number of frames lost, at least 1.
        frames: u32,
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
    /// Sequencer counters. Only the receive front knows them, so
    /// [`StreamPipeline::stats`] leaves them zero.
    pub sequencer: SequencerStats,

    /// Frames decoded.
    pub frames_decoded: u64,

    /// Frames discarded, as estimated by the decoder.
    pub frames_discarded: u64,

    /// Frames decoded inside the monitor window.
    pub window_decoded: u32,

    /// Frames discarded inside the monitor window.
    pub window_discarded: u32,
}

/// The stream a sequencer event belongs to, for routing it to a worker.
pub fn event_stream(event: &SequencerEvent) -> u8 {
    match event {
        SequencerEvent::Chunk { stream, .. } | SequencerEvent::Lost { stream, .. } => *stream,
    }
}

/// Datagram parsing and reordering for the three cameras.
///
/// A malformed datagram changes no state. After [`stop`](Self::stop) every
/// record is dropped until the next [`start_epoch`](Self::start_epoch).
#[derive(Debug)]
pub struct ReceiveFront {
    sequencer: Sequencer,
}

impl ReceiveFront {
    /// Creates a front with no epoch started.
    pub fn new(config: SequencerConfig) -> Self {
        Self {
            sequencer: Sequencer::new(config),
        }
    }

    /// `EPOCH_STARTED` received: accepts `epoch` and clears every stream.
    pub fn start_epoch(&mut self, epoch: u16) {
        self.sequencer.start_epoch(epoch);
    }

    /// Drops every record until the next [`start_epoch`](Self::start_epoch).
    pub fn stop(&mut self) {
        self.sequencer.stop();
    }

    /// The accepted epoch, if any.
    pub fn epoch(&self) -> Option<u16> {
        self.sequencer.epoch()
    }

    /// Handles one UDP datagram from the paired C5.
    ///
    /// Released chunks and loss notices are appended to `events` in stream
    /// order. A datagram that is not a valid record is an error and leaves the
    /// front untouched.
    pub fn push_datagram(
        &mut self,
        datagram: &[u8],
        now_ms: u64,
        events: &mut Vec<SequencerEvent>,
    ) -> Result<PushOutcome, DataError> {
        let record = DataRecord::parse(datagram)?;

        Ok(self.sequencer.push(&record, now_ms, events))
    }

    /// Periodic tick: releases the gaps that timed out into `events`.
    pub fn poll(&mut self, now_ms: u64, events: &mut Vec<SequencerEvent>) {
        self.sequencer.poll(now_ms, events);
    }

    /// Sequencer counters of `stream`; all zero for an id outside 0-2.
    pub fn stats(&self, stream: u8) -> SequencerStats {
        self.sequencer.stats(stream)
    }
}

/// Frame totals of one stream.
#[derive(Clone, Copy, Debug, Default)]
struct Totals {
    decoded: u64,
    discarded: u64,
}

/// Decoding and loss monitoring of one camera.
///
/// It consumes the [`SequencerEvent`]s of its own stream and nothing else, so
/// the application can run one per worker thread.
#[derive(Debug)]
pub struct StreamPipeline {
    stream: u8,
    decoder: StreamDecoder,
    monitor: StreamLossMonitor,
    totals: Totals,

    /// The camera is left out of capture, so its silence is no fault. It is not
    /// part of the epoch: [`start`](Self::start) keeps it.
    excluded: bool,

    /// Reused buffer for the decoder output.
    scratch: Vec<DecodeEvent>,
}

impl StreamPipeline {
    /// Creates a stopped pipeline for camera `stream`.
    pub fn new(stream: u8, policy: LossPolicy) -> Self {
        Self {
            stream,
            decoder: StreamDecoder::new(),
            monitor: StreamLossMonitor::new(stream, policy),
            totals: Totals::default(),
            excluded: false,
            scratch: Vec::new(),
        }
    }

    /// Marks the camera as left out of capture (or back in).
    ///
    /// An excluded stream never asks for a restart, whatever its loss monitor
    /// sees; frames that do arrive are still decoded. The mark survives
    /// [`start`](Self::start) and [`stop`](Self::stop).
    ///
    /// A camera that comes back during an epoch gets a fresh stall interval and
    /// loss window: its silence so far, and the frame that was cut off when it
    /// left, are no reason for a restart.
    pub fn set_excluded(&mut self, excluded: bool, now_ms: u64) {
        if self.excluded && !excluded {
            self.monitor.rearm(now_ms);
        }

        self.excluded = excluded;
    }

    /// Whether the camera is left out of capture.
    pub fn is_excluded(&self) -> bool {
        self.excluded
    }

    /// Epoch start: syncs the decoder at a frame start and arms the monitor.
    pub fn start(&mut self, now_ms: u64) {
        self.decoder.reset();
        self.monitor.start(now_ms);
    }

    /// Capture stopped: no restart is requested until the next [`start`](Self::start).
    pub fn stop(&mut self) {
        self.monitor.stop();
    }

    /// Feeds one event from the front and appends what the decoder reports.
    ///
    /// An event of another stream is ignored.
    pub fn handle(&mut self, event: SequencerEvent, now_ms: u64, events: &mut Vec<PipelineEvent>) {
        if event_stream(&event) != self.stream {
            return;
        }

        match event {
            SequencerEvent::Chunk { payload, .. } => {
                self.monitor.chunks_received(1, now_ms);
                self.decoder.push_chunk(&payload[..], &mut self.scratch);
            }

            SequencerEvent::Lost { first, count, .. } => {
                // The notice comes first: it explains the discard that follows.
                events.push(PipelineEvent::ChunksLost {
                    stream: self.stream,
                    first,
                    count,
                });

                self.monitor.chunks_lost(count, now_ms);
                self.decoder.mark_loss(u64::from(count) * CHUNK_BITS);
            }
        }

        self.report(now_ms, events);
    }

    /// Checks the loss policy at `now_ms`.
    ///
    /// The caller stops the whole pipeline when this returns a reason. An
    /// excluded stream never returns one.
    pub fn check(&mut self, now_ms: u64) -> Option<RestartReason> {
        if self.excluded {
            return None;
        }

        self.monitor.check(now_ms)
    }

    /// Counters of this stream. The sequencer part is left at zero.
    pub fn stats(&self) -> StreamStats {
        let (window_decoded, window_discarded) = self.monitor.window_counts();

        StreamStats {
            sequencer: SequencerStats::default(),
            frames_decoded: self.totals.decoded,
            frames_discarded: self.totals.discarded,
            window_decoded,
            window_discarded,
        }
    }

    /// Turns the decoder output in the scratch buffer into events and monitor input.
    fn report(&mut self, now_ms: u64, events: &mut Vec<PipelineEvent>) {
        for decoded in self.scratch.drain(..) {
            match decoded {
                DecodeEvent::Frame(frame) => {
                    self.totals.decoded += 1;
                    self.monitor.frames_decoded(now_ms);
                    events.push(PipelineEvent::Frame {
                        stream: self.stream,
                        frame,
                    });
                }
                DecodeEvent::Discarded { reason, frames } => {
                    self.totals.discarded += u64::from(frames);
                    self.monitor.frames_discarded(frames, now_ms);
                    events.push(PipelineEvent::FrameDiscarded {
                        stream: self.stream,
                        reason,
                        frames,
                    });
                }
            }
        }
    }
}

/// Datagrams to frames for the three cameras, on the calling thread.
///
/// One [`ReceiveFront`] feeds three [`StreamPipeline`]s. A malformed datagram
/// changes no state. After [`stop`](Self::stop), or after the pipeline asked
/// for a restart, every record is dropped until the next
/// [`start_epoch`](Self::start_epoch).
#[derive(Debug)]
pub struct ReceivePipeline {
    front: ReceiveFront,
    streams: [StreamPipeline; STREAMS],

    /// Reused buffer, so a datagram costs no allocation beyond its own chunk.
    scratch: Vec<SequencerEvent>,
}

impl ReceivePipeline {
    /// Creates a stopped pipeline.
    pub fn new(config: PipelineConfig) -> Self {
        Self {
            front: ReceiveFront::new(config.sequencer),
            streams: std::array::from_fn(|stream| StreamPipeline::new(stream as u8, config.loss)),
            scratch: Vec::new(),
        }
    }

    /// `EPOCH_STARTED` received: accepts `epoch`, syncs every decoder at a
    /// frame start and arms the loss monitors at `now_ms`.
    pub fn start_epoch(&mut self, epoch: u16, now_ms: u64) {
        self.front.start_epoch(epoch);

        for stream in &mut self.streams {
            stream.start(now_ms);
        }
    }

    /// Capture stopped or a restart was requested: drops every record until the
    /// next [`start_epoch`](Self::start_epoch) and never requests a restart.
    pub fn stop(&mut self) {
        self.front.stop();

        for stream in &mut self.streams {
            stream.stop();
        }
    }

    /// The accepted epoch, if any.
    pub fn epoch(&self) -> Option<u16> {
        self.front.epoch()
    }

    /// Marks camera `stream` as left out of capture (or back in), see
    /// [`StreamPipeline::set_excluded`]. An id outside 0-2 is ignored.
    pub fn set_excluded(&mut self, stream: u8, excluded: bool, now_ms: u64) {
        if let Some(pipeline) = self.streams.get_mut(usize::from(stream)) {
            pipeline.set_excluded(excluded, now_ms);
        }
    }

    /// Whether camera `stream` is left out of capture; false for an id outside
    /// 0-2.
    pub fn is_excluded(&self, stream: u8) -> bool {
        self.streams
            .get(usize::from(stream))
            .is_some_and(StreamPipeline::is_excluded)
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
        // The scratch is moved out so `dispatch` can borrow the rest of `self`.
        let mut released = mem::take(&mut self.scratch);
        released.clear();

        let outcome = self.front.push_datagram(datagram, now_ms, &mut released);
        self.dispatch(&mut released, now_ms, events);

        self.scratch = released;

        outcome
    }

    /// Periodic tick, every 5 to 10 ms.
    ///
    /// Gaps that timed out are released like pushed records, then the loss
    /// policy is checked. A restart request stops the pipeline, so it is
    /// returned once per epoch.
    pub fn poll(&mut self, now_ms: u64, events: &mut Vec<PipelineEvent>) -> Option<RestartReason> {
        let mut released = mem::take(&mut self.scratch);
        released.clear();

        self.front.poll(now_ms, &mut released);
        self.dispatch(&mut released, now_ms, events);

        self.scratch = released;

        // The first violating stream, in stream order, wins.
        let reason = self
            .streams
            .iter_mut()
            .find_map(|stream| stream.check(now_ms));

        // Stopping here is what keeps the caller from being asked twice.
        if reason.is_some() {
            self.stop();
        }

        reason
    }

    /// Counters of `stream`; all zero for an id outside 0-2.
    pub fn stats(&self, stream: u8) -> StreamStats {
        let Some(pipeline) = self.streams.get(usize::from(stream)) else {
            return StreamStats::default();
        };

        StreamStats {
            sequencer: self.front.stats(stream),
            ..pipeline.stats()
        }
    }

    /// Routes the front's output to the stream pipelines.
    fn dispatch(
        &mut self,
        released: &mut Vec<SequencerEvent>,
        now_ms: u64,
        events: &mut Vec<PipelineEvent>,
    ) {
        for event in released.drain(..) {
            // The sequencer only knows streams 0-2, so this never skips.
            if let Some(stream) = self.streams.get_mut(usize::from(event_stream(&event))) {
                stream.handle(event, now_ms, events);
            }
        }
    }
}

/// The halves may be moved to worker threads and their events sent back.
const _: () = {
    const fn assert_send<T: Send>() {}

    assert_send::<ReceiveFront>();
    assert_send::<StreamPipeline>();
    assert_send::<PipelineEvent>();
    assert_send::<SequencerEvent>();
};
