//! Cross-check against the golden vectors of the hdl repository
//! (`tests/data/codec_golden_vectors.json`, copied verbatim).

mod common;

use codec::{
    CHUNK_BYTES, DecodeEvent, DiscardReason, ESCAPE_BITS, FRAME_PIXELS, StreamEncoder, reconstruct,
};
use common::*;
use sha2::{Digest, Sha256};

/// The LCG of the golden generator: `state * 1664525 + 1013904223`, output the
/// top byte of the state.
struct Lcg(u32);

impl Lcg {
    fn next_byte(&mut self) -> u8 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);

        (self.0 >> 24) as u8
    }
}

/// The "ramp" frame of the golden vectors, seeded with 1.
fn ramp() -> Pixels {
    let mut lcg = Lcg(1);

    make(|x, y| ((x + 2 * y + usize::from(lcg.next_byte() >> 5)) & 255) as u8)
}

/// The "noise" frame of the golden vectors, seeded with 2.
fn noise() -> Pixels {
    let mut lcg = Lcg(2);

    make(|_, _| lcg.next_byte())
}

/// Lowercase hex of the SHA-256 of `bytes`.
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);

    digest
        .as_slice()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Lowercase hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn golden() -> serde_json::Value {
    serde_json::from_str(include_str!("data/codec_golden_vectors.json"))
        .expect("golden vectors are valid JSON")
}

// The generated input frames and their reconstructions hash to the golden
// digests, which pins the generator, the quantizer and the reconstruction.
#[test]
fn frames_match_golden_digests() {
    let golden = golden();
    let inputs = [ramp(), noise()];

    for (i, input) in inputs.iter().enumerate() {
        let entry = &golden["frames"][i];

        assert_eq!(
            sha256_hex(&input[..]),
            entry["inputSha256"].as_str().unwrap(),
            "input digest of frame {i}"
        );
        assert_eq!(
            sha256_hex(&reconstruct(input)[..]),
            entry["reconstructionSha256"].as_str().unwrap(),
            "reconstruction digest of frame {i}"
        );
    }
}

// Encoding ramp then noise with one encoder gives the golden bit count and the
// golden serialized halfwords.
#[test]
fn stream_matches_golden_bits_and_bytes() {
    let golden = golden();
    let stream = &golden["stream"];

    let mut encoder = StreamEncoder::new();
    encoder.encode_frame(&ramp());
    encoder.encode_frame(&noise());

    assert_eq!(encoder.bits_written(), stream["bits"].as_u64().unwrap());

    let pending = encoder.pending_bytes();

    assert_eq!(
        sha256_hex(pending),
        stream["completeHalfwordsSha256"].as_str().unwrap()
    );
    assert_eq!(hex(&pending[..32]), stream["first32Hex"].as_str().unwrap());
}

// The golden bad-frame stream (ramp ending with the long delimiter, then noise)
// is the normal stream with a second zero word in ramp's delimiter; decoding it
// drops ramp as SensorLine and recovers noise.
#[test]
fn bad_frame_stream_drops_the_flagged_frame() {
    let golden = golden();
    let bad = &golden["badFrameStream"];

    let mut encoder = StreamEncoder::new();
    encoder.encode_frame(&ramp());
    encoder.encode_frame(&noise());

    let mut bits = bits_of(encoder.pending_bytes());
    let ramp_bits = golden["frames"][0]["totalBits"].as_u64().unwrap() as usize;
    let second_word = ramp_bits + ESCAPE_BITS as usize;
    bits.splice(
        second_word..second_word,
        std::iter::repeat_n(0, ESCAPE_BITS as usize),
    );

    assert_eq!(
        encoder.bits_written() + u64::from(ESCAPE_BITS),
        bad["bits"].as_u64().unwrap()
    );

    let bytes = pack(&bits);

    assert_eq!(
        sha256_hex(&bytes),
        bad["completeHalfwordsSha256"].as_str().unwrap()
    );

    // The noise delimiter may be cut off with the last partial halfword, so a
    // third frame follows for the decode, as in the stream test below.
    let mut encoder = StreamEncoder::new();
    encoder.encode_frame(&ramp());
    encoder.encode_frame(&noise());
    encoder.encode_frame(&ramp());

    let mut bits = bits_of(encoder.pending_bytes());
    bits.splice(
        second_word..second_word,
        std::iter::repeat_n(0, ESCAPE_BITS as usize),
    );

    let events = decode_pieces(&pack(&bits), CHUNK_BYTES);

    assert_eq!(
        events[0],
        DecodeEvent::Discarded {
            reason: DiscardReason::SensorLine,
            frames: 1
        }
    );

    let frames = frames_of(events);

    assert!(!frames.is_empty());
    assert_eq!(
        sha256_hex(&frames[0].pixels[..]),
        golden["frames"][1]["reconstructionSha256"]
            .as_str()
            .unwrap()
    );
}

// Three frames through one encoder decode back to the reconstructions of the
// first two, which pins the decoder against the golden stream layout.
#[test]
fn decoder_recovers_golden_frames_from_a_stream() {
    let golden = golden();

    let mut encoder = StreamEncoder::new();
    encoder.encode_frame(&ramp());
    encoder.encode_frame(&noise());
    encoder.encode_frame(&ramp());

    // The third frame's delimiter may be cut off, so only complete halfwords
    // are fed; the first two frames end well before that.
    let bytes = encoder.pending_bytes();
    let frames = frames_of(decode_pieces(bytes, CHUNK_BYTES));

    assert!(frames.len() >= 2);
    assert_eq!(
        sha256_hex(&frames[0].pixels[..]),
        golden["frames"][0]["reconstructionSha256"]
            .as_str()
            .unwrap()
    );
    assert_eq!(
        sha256_hex(&frames[1].pixels[..]),
        golden["frames"][1]["reconstructionSha256"]
            .as_str()
            .unwrap()
    );
    assert_eq!(frames[0].pixels.len(), FRAME_PIXELS);
}
