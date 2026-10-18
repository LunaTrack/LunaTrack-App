//! Shared helpers for the codec integration tests.

#![allow(dead_code)]

use codec::{
    CHUNK_BYTES, DecodeEvent, DiscardReason, FRAME_PIXELS, FRAME_SIZE, Frame, StreamDecoder,
    StreamEncoder, reconstruct,
};

/// A full frame of pixels.
pub type Pixels = Box<[u8; FRAME_PIXELS]>;

/// Tiny deterministic xorshift64 generator.
pub struct XorShift(u64);

impl XorShift {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;

        (x >> 32) as u32
    }

    pub fn byte(&mut self) -> u8 {
        (self.next_u32() >> 8) as u8
    }
}

/// Builds a frame from a per-pixel function of (x, y).
pub fn make(mut f: impl FnMut(usize, usize) -> u8) -> Pixels {
    let mut pixels = vec![0u8; FRAME_PIXELS];

    for (i, p) in pixels.iter_mut().enumerate() {
        *p = f(i % FRAME_SIZE, i / FRAME_SIZE);
    }

    pixels
        .into_boxed_slice()
        .try_into()
        .expect("frame size is fixed")
}

pub fn gradient() -> Pixels {
    make(|x, y| ((x + y) * 255 / (2 * (FRAME_SIZE - 1))) as u8)
}

pub fn random(seed: u64) -> Pixels {
    let mut rng = XorShift::new(seed);
    make(|_, _| rng.byte())
}

pub fn constant(value: u8) -> Pixels {
    make(|_, _| value)
}

/// Alternating 0 and 255: every residual saturates and escapes.
pub fn checkerboard() -> Pixels {
    make(|x, y| if (x + y) % 2 == 0 { 0 } else { 255 })
}

/// Random extreme values, which maximize escape codes and zero runs.
pub fn random_extremes(seed: u64) -> Pixels {
    let mut rng = XorShift::new(seed);
    make(|_, _| if rng.next_u32() & 0x100 == 0 { 0 } else { 255 })
}

/// Stripes and blocks of the extreme values.
pub fn edges() -> Pixels {
    make(|x, y| match (x / 28 + y / 56) % 3 {
        0 => 0,
        1 => 255,
        _ => {
            if x % 2 == 0 {
                255
            } else {
                0
            }
        }
    })
}

/// Smooth content with small noise, a realistic compressible frame.
pub fn smooth_noise(seed: u64) -> Pixels {
    let mut rng = XorShift::new(seed);
    make(|x, y| (60 + x / 3 + y / 5 + usize::from(rng.byte() % 5)) as u8)
}

/// The expected decoder output for each input frame.
pub fn expected(frames: &[Pixels]) -> Vec<Frame> {
    frames
        .iter()
        .map(|f| Frame {
            pixels: reconstruct(f),
        })
        .collect()
}

/// Encodes frames plus a trailing filler frame and returns the whole stream.
///
/// The filler pushes the last real delimiter out of the unfinished halfword
/// so the stream can be fed as complete halfwords.
pub fn encode_stream(frames: &[Pixels]) -> Vec<u8> {
    let (bytes, _) = encode_stream_with_ends(frames);
    bytes
}

/// Like [`encode_stream`], also returning the end bit offset of every real
/// frame's delimiter.
pub fn encode_stream_with_ends(frames: &[Pixels]) -> (Vec<u8>, Vec<u64>) {
    let mut encoder = StreamEncoder::new();
    let mut ends = Vec::new();

    for frame in frames {
        encoder.encode_frame(frame);
        ends.push(encoder.bits_written());
    }

    encoder.encode_frame(&constant(128));

    let mut bytes: Vec<u8> = encoder.take_chunks().iter().flatten().copied().collect();
    bytes.extend_from_slice(encoder.pending_bytes());

    (bytes, ends)
}

/// Splits `bytes` into pieces of `size` bytes (the last may be shorter) and
/// returns every event.
pub fn decode_pieces(bytes: &[u8], size: usize) -> Vec<DecodeEvent> {
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    for piece in bytes.chunks(size) {
        decoder.push_chunk(piece, &mut events);
    }

    events
}

/// Decoded frames of an event list, with discards removed.
pub fn frames_of(events: Vec<DecodeEvent>) -> Vec<Frame> {
    events
        .into_iter()
        .filter_map(|e| match e {
            DecodeEvent::Frame(f) => Some(f),
            DecodeEvent::Discarded { .. } => None,
        })
        .collect()
}

/// Discards of an event list as (reason, frames), with frames removed.
pub fn discards_of(events: &[DecodeEvent]) -> Vec<(DiscardReason, u32)> {
    events
        .iter()
        .filter_map(|e| match e {
            DecodeEvent::Discarded { reason, frames } => Some((*reason, *frames)),
            DecodeEvent::Frame(_) => None,
        })
        .collect()
}

/// Unpacks a serialized stream into bits in transmission order.
pub fn bits_of(bytes: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(bytes.len() * 8);

    for &pair in bytes.as_chunks::<2>().0 {
        let half = u16::from_le_bytes(pair);
        bits.extend((0..16).rev().map(|s| ((half >> s) & 1) as u8));
    }

    bits
}

/// Packs bits into little-endian halfwords, padding the tail with zeros.
pub fn pack(bits: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();

    for group in bits.chunks(16) {
        let mut half = 0u16;

        for i in 0..16 {
            half = (half << 1) | u16::from(group.get(i).copied().unwrap_or(0));
        }

        out.extend_from_slice(&half.to_le_bytes());
    }

    out
}

/// Appends the low `len` bits of `value` (MSB first) to `bits`.
pub fn push_bits(bits: &mut Vec<u8>, value: u32, len: u32) {
    bits.extend((0..len).rev().map(|s| ((value >> s) & 1) as u8));
}

/// Number of whole chunks in a stream.
pub fn chunk_count(bytes: &[u8]) -> usize {
    bytes.len() / CHUNK_BYTES
}
