//! End-to-end tests of `ReceivePipeline` on realistic interleaved traffic.

mod common;

use std::time::Instant;

use codec::{
    CHUNK_BYTES, DiscardReason, Frame, LossPolicy, PipelineConfig, PipelineEvent, ReceivePipeline,
    RestartReason, StreamEncoder, reconstruct,
};
use common::*;
use protocol::data::HEADER_BYTES;
use protocol::{DataError, PushOutcome, encode_record};

/// Camera streams.
const STREAMS: u8 = 3;

/// Bits in one chunk.
const BITS_PER_CHUNK: u64 = (CHUNK_BYTES * 8) as u64;

/// Bits of the delimiter that ends every frame.
const DELIMITER_BITS: u64 = 32;

/// Time between two datagrams on the wire.
const STEP_MS: u64 = 1;

/// One datagram of the traffic, with the identity needed to edit the wire.
#[derive(Clone)]
struct Datagram {
    stream: u8,
    sequence: u32,
    bytes: Vec<u8>,
}

/// Interleaved traffic of the three cameras plus what it must decode to.
struct Traffic {
    wire: Vec<Datagram>,

    /// Reconstruction of every frame, per stream.
    expected: [Vec<Frame>; 3],

    /// Bit offset where each frame's delimiter ends, per stream.
    ends: [Vec<u64>; 3],
}

impl Traffic {
    /// Index of a datagram on the wire.
    fn position(&self, stream: u8, sequence: u32) -> usize {
        self.wire
            .iter()
            .position(|d| d.stream == stream && d.sequence == sequence)
            .unwrap_or_else(|| panic!("no datagram {stream}/{sequence} on the wire"))
    }

    /// Removes a datagram from the wire.
    fn drop_datagram(&mut self, stream: u8, sequence: u32) {
        let index = self.position(stream, sequence);
        self.wire.remove(index);
    }

    /// Sequence of a chunk lying wholly inside the body of `frame`, so losing
    /// it cannot take a delimiter along.
    fn body_chunk(&self, stream: u8, frame: usize) -> u32 {
        let ends = &self.ends[usize::from(stream)];
        let start = if frame == 0 { 0 } else { ends[frame - 1] };
        let end = ends[frame];

        let sequence = ((start + end) / 2 / BITS_PER_CHUNK) as u32;
        let chunk_start = u64::from(sequence) * BITS_PER_CHUNK;

        assert!(chunk_start >= start + DELIMITER_BITS);
        assert!(chunk_start + BITS_PER_CHUNK + DELIMITER_BITS <= end);

        sequence
    }
}

/// Content that differs per stream, frame and salt, from smooth to noisy.
fn content(stream: u8, index: usize, salt: u64) -> Pixels {
    let seed = salt * 1000 + u64::from(stream) * 100 + index as u64;

    match index % 3 {
        0 => smooth_noise(seed),
        1 => {
            let (a, b) = (usize::from(stream) + 2, index + 1);
            make(|x, y| ((x * a + y * b) % 251) as u8)
        }
        _ => random(seed),
    }
}

/// Encodes `frames` frames per stream into records of `epoch`, round-robin
/// interleaved. `salt` makes the content differ between traffics.
fn make_traffic(epoch: u16, frames: usize, salt: u64) -> Traffic {
    let mut expected: [Vec<Frame>; 3] = Default::default();
    let mut ends: [Vec<u64>; 3] = Default::default();
    let mut records: [Vec<Datagram>; 3] = Default::default();

    for stream in 0..STREAMS {
        let index = usize::from(stream);
        let mut encoder = StreamEncoder::new();

        for i in 0..frames {
            let pixels = content(stream, i, salt);

            encoder.encode_frame(&pixels);
            expected[index].push(Frame {
                pixels: reconstruct(&pixels),
            });
            ends[index].push(encoder.bits_written());
        }

        // The filler pushes the last real delimiter into a complete chunk;
        // its own unfinished tail is never sent.
        encoder.encode_frame(&constant(128));

        for (sequence, chunk) in (0u32..).zip(encoder.take_chunks()) {
            records[index].push(Datagram {
                stream,
                sequence,
                bytes: encode_record(stream, epoch, sequence, &chunk).to_vec(),
            });
        }
    }

    // One datagram per stream per round, like three cameras at the same rate.
    let rounds = records.iter().map(Vec::len).max().unwrap_or(0);
    let mut wire = Vec::new();

    for round in 0..rounds {
        for stream in &records {
            wire.extend(stream.get(round).cloned());
        }
    }

    Traffic {
        wire,
        expected,
        ends,
    }
}

/// Default tuning, except for a stall interval no test traffic reaches.
fn config() -> PipelineConfig {
    PipelineConfig {
        loss: LossPolicy {
            stall_ms: 60_000,
            ..LossPolicy::default()
        },
        ..PipelineConfig::default()
    }
}

/// A pipeline with an injected clock and everything it reported.
struct Rig {
    pipeline: ReceivePipeline,
    now: u64,
    events: Vec<PipelineEvent>,

    /// Result of every pushed datagram.
    outcomes: Vec<Result<PushOutcome, DataError>>,

    /// Restart requests as (number of datagrams pushed so far, reason).
    restarts: Vec<(usize, RestartReason)>,
}

impl Rig {
    /// A pipeline that has started `epoch` at time 0.
    fn new(config: PipelineConfig, epoch: u16) -> Self {
        let mut pipeline = ReceivePipeline::new(config);
        pipeline.start_epoch(epoch, 0);

        Self {
            pipeline,
            now: 0,
            events: Vec::new(),
            outcomes: Vec::new(),
            restarts: Vec::new(),
        }
    }

    /// Pushes one datagram, then ticks, like the application's event loop.
    fn feed(&mut self, bytes: &[u8]) -> Result<PushOutcome, DataError> {
        self.now += STEP_MS;

        let outcome = self
            .pipeline
            .push_datagram(bytes, self.now, &mut self.events);
        self.outcomes.push(outcome);
        self.tick();

        outcome
    }

    /// Feeds a whole wire.
    fn feed_all(&mut self, wire: &[Datagram]) {
        for datagram in wire {
            let _ = self.feed(&datagram.bytes);
        }
    }

    /// Lets `ms` pass with no datagrams, ticking every 5 ms.
    fn idle(&mut self, ms: u64) {
        for _ in 0..ms / 5 {
            self.now += 5;
            self.tick();
        }
    }

    /// One poll, recording a restart request.
    fn tick(&mut self) {
        if let Some(reason) = self.pipeline.poll(self.now, &mut self.events) {
            self.restarts.push((self.outcomes.len(), reason));
        }
    }
}

/// Frames reported for `stream`.
fn frames_of_stream(events: &[PipelineEvent], stream: u8) -> Vec<&Frame> {
    events
        .iter()
        .filter_map(|event| match event {
            PipelineEvent::Frame { stream: s, frame } if *s == stream => Some(frame),
            _ => None,
        })
        .collect()
}

/// Discard reasons reported for `stream`.
fn discards_of_stream(events: &[PipelineEvent], stream: u8) -> Vec<DiscardReason> {
    events
        .iter()
        .filter_map(|event| match event {
            PipelineEvent::FrameDiscarded { stream: s, reason } if *s == stream => Some(*reason),
            _ => None,
        })
        .collect()
}

/// Loss notices as (stream, first, count).
fn lost_of(events: &[PipelineEvent]) -> Vec<(u8, u32, u32)> {
    events
        .iter()
        .filter_map(|event| match event {
            PipelineEvent::ChunksLost {
                stream,
                first,
                count,
            } => Some((*stream, *first, *count)),
            _ => None,
        })
        .collect()
}

/// Asserts that `got` is `want` in order with some frames missing, and
/// returns the indices of the missing ones. A wrong frame fails the test.
fn missing_frames(got: &[&Frame], want: &[Frame]) -> Vec<usize> {
    let mut missing = Vec::new();
    let mut next = 0;

    for frame in got {
        let found = want[next..]
            .iter()
            .position(|w| w == *frame)
            .unwrap_or_else(|| panic!("a decoded frame matches no expected frame"));

        missing.extend(next..next + found);
        next += found + 1;
    }

    missing.extend(next..want.len());

    missing
}

/// Asserts that `stream` decoded every expected frame exactly, in order.
fn assert_exact(events: &[PipelineEvent], traffic: &Traffic, stream: u8) {
    let got = frames_of_stream(events, stream);

    assert_eq!(
        missing_frames(&got, &traffic.expected[usize::from(stream)]),
        Vec::<usize>::new(),
        "stream {stream} lost frames"
    );
    assert!(discards_of_stream(events, stream).is_empty());
}

/// Asserts that only frame `lost` of `stream` is missing and was discarded
/// once with `reason`.
fn assert_only_frame_lost(
    events: &[PipelineEvent],
    traffic: &Traffic,
    stream: u8,
    lost: usize,
    reason: DiscardReason,
) {
    let got = frames_of_stream(events, stream);

    assert_eq!(
        missing_frames(&got, &traffic.expected[usize::from(stream)]),
        vec![lost],
        "stream {stream}"
    );
    assert_eq!(discards_of_stream(events, stream), vec![reason]);
}

// Undisturbed traffic decodes every frame of every stream exactly and in
// order, with no discard, no loss notice and no restart request.
#[test]
fn clean_run_decodes_everything() {
    let traffic = make_traffic(1, 6, 1);
    let mut rig = Rig::new(config(), 1);

    rig.feed_all(&traffic.wire);

    for stream in 0..STREAMS {
        assert_exact(&rig.events, &traffic, stream);

        let stats = rig.pipeline.stats(stream);
        assert_eq!(stats.frames_decoded, 6);
        assert_eq!(stats.frames_discarded, 0);
        assert_eq!(stats.window_discarded, 0);
        assert_eq!(stats.sequencer.lost, 0);
    }
    assert!(lost_of(&rig.events).is_empty());
    assert!(rig.restarts.is_empty());
    assert!(rig.outcomes.iter().all(|o| *o == Ok(PushOutcome::Accepted)));
}

// One dropped datagram inside a frame discards exactly that frame of that
// stream; the next frame and the other streams are unaffected, and no restart
// is requested.
#[test]
fn dropped_datagram_costs_one_frame() {
    let mut traffic = make_traffic(1, 6, 2);
    let lost = traffic.body_chunk(1, 2);
    traffic.drop_datagram(1, lost);
    let mut rig = Rig::new(config(), 1);

    rig.feed_all(&traffic.wire);
    rig.idle(50);

    assert_only_frame_lost(&rig.events, &traffic, 1, 2, DiscardReason::Loss);
    assert_exact(&rig.events, &traffic, 0);
    assert_exact(&rig.events, &traffic, 2);
    assert_eq!(lost_of(&rig.events), vec![(1, lost, 1)]);
    assert_eq!(rig.pipeline.stats(1).sequencer.lost, 1);
    assert!(rig.restarts.is_empty());
}

// A duplicated datagram and an adjacent swap cost no frame: the sequencer
// absorbs both, and the counters show what happened.
#[test]
fn duplicate_and_reorder_lose_nothing() {
    let mut traffic = make_traffic(1, 6, 3);

    // Stream 0: chunk 11 overtakes chunk 10, and 11 arrives twice.
    let (a, b) = (traffic.position(0, 10), traffic.position(0, 11));
    traffic.wire.swap(a, b);
    let copy = traffic.wire[a].clone();
    traffic.wire.insert(a + 1, copy);

    // Stream 2: chunk 5 arrives again after chunk 9 was released.
    let late = traffic.position(2, 9) + 1;
    let copy = traffic.wire[traffic.position(2, 5)].clone();
    traffic.wire.insert(late, copy);

    let mut rig = Rig::new(config(), 1);

    rig.feed_all(&traffic.wire);

    for stream in 0..STREAMS {
        assert_exact(&rig.events, &traffic, stream);
    }
    assert!(lost_of(&rig.events).is_empty());
    assert_eq!(rig.pipeline.stats(0).sequencer.reordered, 1);
    assert_eq!(rig.pipeline.stats(0).sequencer.duplicates, 1);
    assert_eq!(rig.pipeline.stats(2).sequencer.stale, 1);
    assert!(rig.restarts.is_empty());
}

// A datagram with a flipped payload bit fails its CRC, is dropped like a
// lost one, and costs only the frame it was in.
#[test]
fn corrupted_datagram_is_a_loss() {
    let mut traffic = make_traffic(1, 6, 4);
    let victim = traffic.body_chunk(0, 3);
    let index = traffic.position(0, victim);
    traffic.wire[index].bytes[HEADER_BYTES + 100] ^= 0x10;
    let mut rig = Rig::new(config(), 1);

    rig.feed_all(&traffic.wire);
    rig.idle(50);

    assert!(matches!(rig.outcomes[index], Err(DataError::BadCrc { .. })));
    assert_only_frame_lost(&rig.events, &traffic, 0, 3, DiscardReason::Loss);
    assert_exact(&rig.events, &traffic, 1);
    assert_exact(&rig.events, &traffic, 2);
    assert_eq!(lost_of(&rig.events), vec![(0, victim, 1)]);
    assert!(rig.restarts.is_empty());
}

// Losing every third datagram of one stream requests exactly one restart for
// that stream; the pipeline then drops everything until the next epoch, whose
// traffic decodes cleanly.
#[test]
fn sustained_loss_requests_one_restart_then_stops() {
    let mut traffic = make_traffic(1, 8, 5);
    let mut seen = 0;
    traffic.wire.retain(|d| {
        if d.stream != 1 {
            return true;
        }
        seen += 1;
        seen % 3 != 0
    });
    let mut rig = Rig::new(config(), 1);

    rig.feed_all(&traffic.wire);

    let [(at, reason)] = rig.restarts[..] else {
        panic!("expected exactly one restart, got {:?}", rig.restarts);
    };
    assert!(matches!(reason, RestartReason::LossRate { stream: 1, .. }));
    assert!(at < traffic.wire.len(), "the restart came before the end");

    // After the request nothing is accepted and nothing is asked again.
    assert!(
        rig.outcomes[at..]
            .iter()
            .all(|o| *o == Ok(PushOutcome::OtherEpoch))
    );
    assert_eq!(rig.pipeline.epoch(), None);
    rig.idle(5000);
    assert_eq!(rig.restarts.len(), 1);

    // A new epoch re-arms the pipeline.
    let fresh = make_traffic(2, 3, 6);
    let mark = rig.events.len();
    rig.pipeline.start_epoch(2, rig.now);
    rig.feed_all(&fresh.wire);

    for stream in 0..STREAMS {
        assert_exact(&rig.events[mark..], &fresh, stream);
    }
    assert_eq!(rig.restarts.len(), 1);
}

// A stream that goes silent while the others continue is reported as stalled
// once its silence reaches the stall interval.
#[test]
fn silent_stream_stalls() {
    let mut traffic = make_traffic(1, 8, 7);
    let config = PipelineConfig {
        loss: LossPolicy {
            stall_ms: 250,
            ..LossPolicy::default()
        },
        ..PipelineConfig::default()
    };

    // Stream 2 sends just over two frames' worth, then nothing.
    let cut = (traffic.ends[2][1] / BITS_PER_CHUNK + 1) as u32;
    traffic.wire.retain(|d| d.stream != 2 || d.sequence <= cut);
    let mut rig = Rig::new(config, 1);

    rig.feed_all(&traffic.wire);

    let [(_, reason)] = rig.restarts[..] else {
        panic!("expected exactly one restart, got {:?}", rig.restarts);
    };
    assert!(matches!(
        reason,
        RestartReason::Stall { stream: 2, since_ms } if since_ms >= 250
    ));

    // The healthy streams were cut off by the restart, but what they decoded
    // is a clean prefix.
    for stream in 0..2 {
        let got = frames_of_stream(&rig.events, stream);
        let missing = missing_frames(&got, &traffic.expected[usize::from(stream)]);

        assert!(!got.is_empty());
        assert!(missing.iter().enumerate().all(|(i, m)| *m == got.len() + i));
        assert!(discards_of_stream(&rig.events, stream).is_empty());
    }
}

// Datagrams of an old epoch are ignored once a new epoch starts, even when
// interleaved with the new traffic, and the new epoch decodes from sequence 0
// as if the old one never happened.
#[test]
fn old_epoch_is_ignored_after_a_new_one_starts() {
    let old = make_traffic(5, 6, 8);
    let new = make_traffic(6, 6, 9);
    let mut rig = Rig::new(config(), 5);

    // The old epoch is cut mid-stream, with frames in progress.
    let cut = 100;
    rig.feed_all(&old.wire[..cut]);
    rig.pipeline.start_epoch(6, rig.now);
    let mark = rig.events.len();

    // What the old epoch still has in flight arrives between the new records.
    let tail = &old.wire[cut..];

    for i in 0..new.wire.len().max(tail.len()) {
        if let Some(datagram) = tail.get(i) {
            assert_eq!(rig.feed(&datagram.bytes), Ok(PushOutcome::OtherEpoch));
        }
        if let Some(datagram) = new.wire.get(i) {
            assert_eq!(rig.feed(&datagram.bytes), Ok(PushOutcome::Accepted));
        }
    }

    for stream in 0..STREAMS {
        assert_exact(&rig.events[mark..], &new, stream);
    }
    assert_eq!(rig.pipeline.epoch(), Some(6));
    assert!(rig.restarts.is_empty());
}

// A gap that nothing follows is released by poll after the sequencer's wait:
// the loss is reported while the wire is silent, and decoding then continues.
#[test]
fn gap_times_out_through_poll() {
    let mut traffic = make_traffic(1, 6, 10);
    let lost = traffic.body_chunk(0, 2);
    let after = traffic.position(0, lost + 1);
    traffic.drop_datagram(0, lost);
    let (before_pause, after_pause) = traffic.wire.split_at(after);
    let mut rig = Rig::new(config(), 1);

    // The wire pauses right after the chunk that follows the gap.
    rig.feed_all(before_pause);
    assert!(lost_of(&rig.events).is_empty(), "the gap is still waiting");
    rig.idle(30);

    assert_eq!(lost_of(&rig.events), vec![(0, lost, 1)]);

    rig.feed_all(after_pause);

    assert_only_frame_lost(&rig.events, &traffic, 0, 2, DiscardReason::Loss);
    assert_exact(&rig.events, &traffic, 1);
    assert_exact(&rig.events, &traffic, 2);
    assert!(rig.restarts.is_empty());
}

// A malformed datagram is an error and changes nothing: statistics, epoch and
// the decoding of the records that follow are the same as without it.
#[test]
fn malformed_datagram_changes_no_state() {
    let traffic = make_traffic(1, 4, 11);
    let mut rig = Rig::new(config(), 1);
    let half = traffic.wire.len() / 2;

    rig.feed_all(&traffic.wire[..half]);
    let before: Vec<_> = (0..STREAMS).map(|s| rig.pipeline.stats(s)).collect();
    let events_before = rig.events.len();

    let mut bad_magic = traffic.wire[half].bytes.clone();
    bad_magic[0] ^= 0xFF;

    assert_eq!(
        rig.feed(&traffic.wire[half].bytes[..100]),
        Err(DataError::BadLength(100))
    );
    assert!(matches!(rig.feed(&bad_magic), Err(DataError::BadMagic(_))));
    assert_eq!(rig.feed(&[]), Err(DataError::BadLength(0)));

    let after: Vec<_> = (0..STREAMS).map(|s| rig.pipeline.stats(s)).collect();
    assert_eq!(before, after);
    assert_eq!(rig.events.len(), events_before);
    assert_eq!(rig.pipeline.epoch(), Some(1));

    rig.feed_all(&traffic.wire[half..]);

    for stream in 0..STREAMS {
        assert_exact(&rig.events, &traffic, stream);
    }
}

// A stream id outside 0-2 reports default statistics.
#[test]
fn stats_of_unknown_stream_are_default() {
    let pipeline = ReceivePipeline::new(config());

    assert_eq!(pipeline.stats(3), codec::StreamStats::default());
    assert_eq!(pipeline.epoch(), None);
}

// Not a correctness test: prints how fast the pipeline turns datagrams into
// frames. Run with `cargo test -p codec --release -- --ignored --nocapture throughput`.
#[test]
#[ignore = "benchmark; run in release mode"]
fn throughput() {
    let traffic = make_traffic(1, 20, 12);
    let mut pipeline = ReceivePipeline::new(config());
    let mut events = Vec::new();
    let mut decoded = 0usize;
    let mut now = 0;

    pipeline.start_epoch(1, now);

    let started = Instant::now();

    for datagram in &traffic.wire {
        now += STEP_MS;

        let outcome = pipeline.push_datagram(&datagram.bytes, now, &mut events);
        assert_eq!(outcome, Ok(PushOutcome::Accepted));

        // Count and drop the frames as an application would consume them.
        decoded += events
            .drain(..)
            .filter(|e| matches!(e, PipelineEvent::Frame { .. }))
            .count();
    }

    let seconds = started.elapsed().as_secs_f64();
    let payload = (traffic.wire.len() * CHUNK_BYTES) as f64;

    assert_eq!(decoded, 60);
    println!(
        "{decoded} frames, {:.2} MB of payload in {:.1} ms: {:.1} MB/s, {:.0} frames/s",
        payload / 1e6,
        seconds * 1e3,
        payload / 1e6 / seconds,
        decoded as f64 / seconds
    );
}
