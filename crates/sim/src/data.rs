//! Data thread: synthetic frames, encoding, pacing and data fault injection.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use codec::{CHUNK_BYTES, StreamEncoder};
use protocol::data::{HEADER_BYTES, PAYLOAD_BYTES, RECORD_BYTES, STREAM_COUNT};
use protocol::{DataKey, encode_record, encrypt_record};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

use crate::config::{FaultConfig, chance};
use crate::shared::{Shared, lock};
use crate::synth::synthetic_frame;

/// Camera streams.
const STREAMS: usize = STREAM_COUNT as usize;

/// Share of a frame interval over which one frame's records are spread. The
/// rest is slack, so the last record leaves before the next frame is encoded.
const PACING_SPAN: f64 = 0.85;

/// Records of one stream sent per poll step, at most.
const MAX_BURST: usize = 3;

/// Idle poll interval while capture is stopped.
const IDLE_SLEEP: Duration = Duration::from_millis(2);

/// Poll interval while capture runs.
const RUN_SLEEP: Duration = Duration::from_millis(1);

// Records and chunks must have the same payload size for the copy below.
const _: () = assert!(CHUNK_BYTES == PAYLOAD_BYTES);

/// One record waiting for its send time.
struct Scheduled {
    due: Instant,
    seq: u32,
    payload: Box<[u8; PAYLOAD_BYTES]>,
}

/// A finished datagram held back by the reorder fault.
type Held = Box<[u8; RECORD_BYTES]>;

/// State of one capture run, rebuilt on every START or RESTART.
struct Run {
    epoch: u16,
    dest: SocketAddr,
    key: Option<DataKey>,
    socket: UdpSocket,
    encoders: [StreamEncoder; STREAMS],
    next_seq: [u32; STREAMS],
    next_frame_index: [u64; STREAMS],
    next_frame_at: [Instant; STREAMS],
    queues: [VecDeque<Scheduled>; STREAMS],
    held: [Option<Held>; STREAMS],
    intervals: [Duration; STREAMS],
}

impl Run {
    /// Starts a run whose first frames leave staggered across one interval.
    fn new(
        epoch: u16,
        dest: SocketAddr,
        key: Option<DataKey>,
        intervals: [Duration; STREAMS],
        now: Instant,
    ) -> Option<Self> {
        let local: SocketAddr = match dest {
            SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
            SocketAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
        };
        let socket = UdpSocket::bind(local).ok()?;

        Some(Self {
            epoch,
            dest,
            key,
            socket,
            encoders: std::array::from_fn(|_| StreamEncoder::new()),
            next_seq: [0; STREAMS],
            next_frame_index: [0; STREAMS],
            next_frame_at: std::array::from_fn(|s| now + intervals[s].mul_f64(s as f64 / 3.0)),
            queues: std::array::from_fn(|_| VecDeque::new()),
            held: std::array::from_fn(|_| None),
            intervals,
        })
    }

    /// Encodes the frames that are due and sends the records that are due.
    fn step(&mut self, now: Instant, rng: &mut StdRng, shared: &Shared) {
        let faults = shared.faults();
        let streaming = shared.streaming();

        for (stream, streaming) in streaming.into_iter().enumerate() {
            // A dead camera has nothing to encode and nothing to send.
            if !streaming {
                self.cut(stream);
                continue;
            }

            if now >= self.next_frame_at[stream] {
                self.produce(stream, now, shared);
            }

            // After a stall (a slow debug build, a busy machine) many records
            // are overdue; sending only a few per step spreads the catch-up
            // instead of bursting, which Windows loopback answers with drops.
            for _ in 0..MAX_BURST {
                if !self.queues[stream].front().is_some_and(|r| r.due <= now) {
                    break;
                }
                let Some(record) = self.queues[stream].pop_front() else {
                    break;
                };
                self.emit(stream, &record, &faults, rng, shared);
            }
        }
    }

    /// The camera went silent, usually in the middle of a frame: what was not
    /// sent yet never existed, so the sequence goes on without a gap.
    fn cut(&mut self, stream: usize) {
        if let Some(first) = self.queues[stream].front() {
            self.next_seq[stream] = first.seq;
            self.queues[stream].clear();
        }
    }

    /// Encodes the next frame of `stream` and schedules its complete chunks
    /// evenly across the pacing span.
    fn produce(&mut self, stream: usize, now: Instant, shared: &Shared) {
        let index = self.next_frame_index[stream];
        self.next_frame_index[stream] += 1;

        let pixels = synthetic_frame(stream as u8, index);
        self.encoders[stream].encode_frame(&pixels);
        let chunks = self.encoders[stream].take_chunks();
        shared.stat(|s| s.frames_encoded[stream] += 1);

        let interval = self.intervals[stream];
        let count = chunks.len().max(1) as f64;
        for (i, chunk) in chunks.into_iter().enumerate() {
            let offset = interval.mul_f64(PACING_SPAN * i as f64 / count);
            let seq = self.next_seq[stream];
            self.next_seq[stream] = seq.wrapping_add(1);

            self.queues[stream].push_back(Scheduled {
                due: now + offset,
                seq,
                payload: Box::new(chunk),
            });
        }

        // Skip missed slots instead of bursting to catch up.
        self.next_frame_at[stream] += interval;
        if self.next_frame_at[stream] + interval < now {
            self.next_frame_at[stream] = now + interval;
        }
    }

    /// Applies the data faults to one record and sends the result.
    fn emit(
        &mut self,
        stream: usize,
        record: &Scheduled,
        faults: &FaultConfig,
        rng: &mut StdRng,
        shared: &Shared,
    ) {
        if chance(rng, faults.drop_rate) {
            shared.stat(|s| s.records_dropped += 1);
            return;
        }

        // A bit flip happens before encoding, so the CRC covers the damage.
        let mut payload = record.payload.clone();
        if chance(rng, faults.bit_flip_rate) {
            flip_bit(&mut payload[..], rng);
            shared.stat(|s| s.records_bit_flipped += 1);
        }

        let mut wire = Box::new(encode_record(
            stream as u8,
            self.epoch,
            record.seq,
            &payload,
        ));

        // Encryption comes first: the CRC was computed over the plaintext with
        // flags zero, exactly as the AG32 does, and the C5 only encrypts.
        if let Some(key) = &self.key {
            encrypt_record(&mut wire, key);
            shared.stat(|s| s.records_encrypted += 1);
        }

        // A flip after encoding leaves the stored CRC stale (on an encrypted
        // record the receiver decrypts it first, so the CRC check still fails).
        if chance(rng, faults.crc_corrupt_rate) {
            flip_bit(&mut wire[HEADER_BYTES..], rng);
            shared.stat(|s| s.records_crc_corrupted += 1);
        }

        // Reorder: hold this record and release it behind the next one.
        if self.held[stream].is_none() && chance(rng, faults.reorder_rate) {
            shared.stat(|s| s.records_reordered += 1);
            self.held[stream] = Some(wire);
            return;
        }

        self.send(stream, &wire[..], shared);
        if chance(rng, faults.duplicate_rate) {
            shared.stat(|s| s.records_duplicated += 1);
            self.send(stream, &wire[..], shared);
        }
        if let Some(held) = self.held[stream].take() {
            self.send(stream, &held[..], shared);
        }
    }

    /// Counts the records still held for reordering when the run ends: they
    /// are never sent, so they count as dropped.
    fn abandon(self, shared: &Shared) {
        let lost = self.held.iter().flatten().count() as u64;
        shared.stat(|s| s.records_dropped += lost);
    }

    /// Sends one datagram and counts it.
    fn send(&self, stream: usize, bytes: &[u8], shared: &Shared) {
        match self.socket.send_to(bytes, self.dest) {
            Ok(_) => shared.stat(|s| s.records_sent[stream] += 1),
            Err(_) => shared.stat(|s| s.data_send_errors += 1),
        }
    }
}

/// Flips one random bit of `bytes`.
fn flip_bit(bytes: &mut [u8], rng: &mut StdRng) {
    let bit = rng.random_range(0..bytes.len() * 8);
    bytes[bit / 8] ^= 1 << (bit % 8);
}

/// Frame interval of a stream at `fps` frames per second. A rate below 1 is
/// raised to 1, so that a broken value cannot stall the stream.
fn frame_interval(fps: f32) -> Duration {
    Duration::from_secs_f64(1.0 / f64::from(fps.max(1.0)))
}

/// Data thread body. Follows the run requested through [`Shared::set_run`].
/// Each stream runs at its camera's `FRAME_RATE` from the start of the run, or
/// at `fps_override` when one is given.
pub(crate) fn run(shared: Arc<Shared>, fps_override: Option<f32>, seed: u64) {
    let mut rng = StdRng::seed_from_u64(seed);

    let mut generation = 0;
    let mut current: Option<Run> = None;

    while !shared.shutdown.load(Ordering::Relaxed) {
        let ctl = lock(&shared.data).clone();

        // A new generation means START, RESTART, STOP or connection end:
        // everything queued belongs to the old run and is discarded.
        if ctl.generation != generation {
            generation = ctl.generation;
            if let Some(old) = current.take() {
                old.abandon(&shared);
            }

            current = ctl.run.and_then(|(epoch, dest)| {
                let intervals = ctl
                    .rates
                    .map(|rate| frame_interval(fps_override.unwrap_or(rate)));
                let run = Run::new(epoch, dest, ctl.key.clone(), intervals, Instant::now());
                if run.is_none() {
                    shared.stat(|s| s.data_bind_errors += 1);
                    shared.log("data socket bind failed; capture runs without data");
                }
                run
            });
        }

        match current.as_mut() {
            Some(run) => {
                run.step(Instant::now(), &mut rng, &shared);
                thread::sleep(RUN_SLEEP);
            }
            None => thread::sleep(IDLE_SLEEP),
        }
    }
}
