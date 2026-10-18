//! Loss, malformed-stream and reset behaviour of the decoder.

mod common;

use codec::{
    CHUNK_BYTES, DecodeEvent, DiscardReason, ESCAPE_BITS, Frame, StreamDecoder, StreamEncoder,
};
use common::*;

const BITS_PER_CHUNK: u64 = (CHUNK_BYTES * 8) as u64;

/// Encodes `frames` and returns the stream bits (with a filler frame).
fn stream_bits(frames: &[Pixels]) -> Vec<u8> {
    bits_of(&encode_stream(frames))
}

/// Builds a stream from raw `prefix` bits followed by encoded frames, and
/// decodes it with 2-byte pieces.
fn decode_prefixed(prefix: &[u8], frames: &[Pixels]) -> Vec<DecodeEvent> {
    let mut bits = prefix.to_vec();
    bits.extend(stream_bits(frames));

    decode_pieces(&pack(&bits), 2)
}

/// Asserts that `events` starts with a discard of `reason` followed by the
/// frame `want`.
fn assert_discard_then_frame(events: &[DecodeEvent], reason: DiscardReason, want: &Pixels) {
    assert_eq!(events[0], DecodeEvent::Discarded(reason));
    assert_eq!(
        events[1],
        DecodeEvent::Frame(Frame {
            pixels: codec::reconstruct(want)
        }),
        "the frame after the {reason:?} must decode"
    );
}

// Dropping any single chunk never yields a wrong frame, and every frame whose
// start delimiter lies wholly after the gap (or that ended before it) decodes.
#[test]
fn resync_after_loss_at_every_chunk() {
    let frames: Vec<Pixels> = (0..4).map(|i| smooth_noise(40 + i)).collect();
    let (bytes, ends) = encode_stream_with_ends(&frames);
    let want = expected(&frames);
    let chunks = chunk_count(&bytes);
    let fed_bits = chunks as u64 * BITS_PER_CHUNK;

    for dropped in 0..chunks {
        let gap_start = dropped as u64 * BITS_PER_CHUNK;
        let gap_end = gap_start + BITS_PER_CHUNK;

        let mut decoder = StreamDecoder::new();
        let mut events = Vec::new();

        for (index, chunk) in bytes.as_chunks::<CHUNK_BYTES>().0.iter().enumerate() {
            if index == dropped {
                decoder.mark_loss(&mut events);
            } else {
                decoder.push_chunk(chunk, &mut events);
            }
        }

        let got = frames_of(events);

        // Never a wrong frame, and order is preserved.
        let mut next = 0;
        for frame in &got {
            let found = want[next..].iter().position(|w| w == frame);
            let index = found.unwrap_or_else(|| panic!("drop {dropped}: wrong frame emitted"));
            next += index + 1;
        }

        // Frames that must survive: finished before the gap, or started by a
        // delimiter that lies wholly after it.
        for (i, &end) in ends.iter().enumerate() {
            let before_gap = end <= gap_start;
            let start_after_gap = i > 0 && ends[i - 1] - 32 >= gap_end && end <= fed_bits;

            if before_gap || start_after_gap {
                assert!(got.contains(&want[i]), "drop {dropped}: frame {i} missing");
            }
        }
    }
}

// mark_loss on a decoder that has consumed nothing of a frame only switches to
// hunting, with no event.
#[test]
fn loss_at_frame_start_emits_nothing() {
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.mark_loss(&mut events);

    assert!(events.is_empty());
    assert!(decoder.is_hunting());
}

// A loss in the middle of a frame discards it exactly once; a second loss while
// hunting adds no event.
#[test]
fn loss_mid_frame_emits_one_loss() {
    let bytes = encode_stream(&[random(7)]);
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.push_chunk(&bytes[..CHUNK_BYTES], &mut events);
    assert!(!decoder.is_hunting());

    decoder.mark_loss(&mut events);
    decoder.mark_loss(&mut events);

    assert_eq!(events, vec![DecodeEvent::Discarded(DiscardReason::Loss)]);
    assert!(decoder.is_hunting());
}

// Hunting consumes arbitrary bits silently and syncs after the delimiter, so
// the following frame decodes.
#[test]
fn hunting_skips_garbage_then_decodes_next_frame() {
    let frames = vec![random(11), smooth_noise(12)];
    let bytes = encode_stream(&frames);

    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.mark_loss(&mut events);
    decoder.push_chunk(&bytes, &mut events);

    // The first frame is skipped while hunting; only the second decodes.
    let got = frames_of(events);
    assert_eq!(got[0], expected(&frames)[1]);
}

// An escape word whose value is 1..=17 is invalid; the frame is discarded and
// the decoder recovers on the following frame.
#[test]
fn bad_escape_value_is_discarded() {
    let mut prefix = Vec::new();
    push_bits(&mut prefix, 0, 9);
    push_bits(&mut prefix, 5, 7);

    let frames = [random(1), smooth_noise(2)];
    let events = decode_prefixed(&prefix, &frames);

    assert_discard_then_frame(&events, DiscardReason::BadEscape, &frames[1]);
}

// The first delimiter word without the second is discarded, then the decoder
// recovers on the following frame.
#[test]
fn missing_second_delimiter_word_is_discarded() {
    let mut prefix = Vec::new();
    push_bits(&mut prefix, 0, ESCAPE_BITS);
    push_bits(&mut prefix, 2, ESCAPE_BITS);

    let frames = [random(3), smooth_noise(4)];
    let events = decode_prefixed(&prefix, &frames);

    assert_discard_then_frame(&events, DiscardReason::BadDelimiter, &frames[1]);
}

// More codes than a frame holds, with no delimiter, is discarded and the
// decoder recovers on the following frame.
#[test]
fn too_many_pixels_is_discarded() {
    let mut prefix = Vec::new();
    for _ in 0..=codec::FRAME_PIXELS {
        // Quotient 0, remainder 0: the two-bit code "10".
        push_bits(&mut prefix, 0b10, 2);
    }

    let frames = [random(5), smooth_noise(6)];
    let events = decode_prefixed(&prefix, &frames);

    assert_discard_then_frame(&events, DiscardReason::TooManyPixels, &frames[1]);
}

// A delimiter before the frame is complete is reported, but it is a valid frame
// start, so the next frame decodes without hunting.
#[test]
fn early_delimiter_keeps_sync() {
    let mut prefix = Vec::new();
    for _ in 0..100 {
        push_bits(&mut prefix, 0b10, 2);
    }
    push_bits(&mut prefix, 0, ESCAPE_BITS);
    push_bits(&mut prefix, 1, ESCAPE_BITS);

    let frames = [smooth_noise(8)];
    let mut bits = prefix;
    bits.extend(stream_bits(&frames));

    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();
    decoder.push_chunk(&pack(&bits), &mut events);

    // Frame 1 decoding right after the discard shows the decoder never hunted.
    assert_discard_then_frame(&events, DiscardReason::EarlyDelimiter, &frames[0]);
}

// reset() in the middle of a frame (or while hunting) drops everything, and a
// fresh stream then decodes completely.
#[test]
fn reset_mid_frame_then_fresh_stream() {
    let old = encode_stream(&[random(20)]);
    let frames = vec![gradient(), smooth_noise(21)];
    let fresh = encode_stream(&frames);

    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.push_chunk(&old[..CHUNK_BYTES * 3], &mut events);
    decoder.reset();
    decoder.push_chunk(&fresh, &mut events);

    let got = frames_of(events);
    assert_eq!(got[..2], expected(&frames)[..]);

    // The same holds when the decoder was hunting before the reset.
    decoder.mark_loss(&mut Vec::new());
    assert!(decoder.is_hunting());
    decoder.reset();
    assert!(!decoder.is_hunting());
}

// The encoder's pending tail plus chunks reproduces the decoder input for a
// frame ending exactly on arbitrary bit positions (smoke test of the API).
#[test]
fn encoder_chunks_feed_decoder() {
    let mut encoder = StreamEncoder::new();
    let frames = vec![checkerboard(), gradient()];

    for frame in &frames {
        encoder.encode_frame(frame);
    }
    encoder.encode_frame(&constant(1));

    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    for chunk in encoder.take_chunks() {
        decoder.push_chunk(&chunk, &mut events);
    }
    decoder.push_chunk(encoder.pending_bytes(), &mut events);

    assert_eq!(frames_of(events)[..2], expected(&frames)[..]);
}
