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

/// A decoder that has seen `frames` complete, so it has a frame length
/// estimate, and is then reset to a frame start like at an epoch start.
fn warmed(frames: &[Pixels]) -> StreamDecoder {
    let mut decoder = StreamDecoder::new();

    decoder.push_chunk(&encode_stream(frames), &mut Vec::new());
    decoder.reset();

    decoder
}

/// Asserts that `events` starts with a one-frame discard of `reason` followed
/// by the frame `want`.
fn assert_discard_then_frame(events: &[DecodeEvent], reason: DiscardReason, want: &Pixels) {
    assert_eq!(events[0], DecodeEvent::Discarded { reason, frames: 1 });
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
                decoder.mark_loss(BITS_PER_CHUNK);
            } else {
                decoder.push_chunk(chunk, &mut events);
            }
        }

        // One gap is reported at most once, when the hunt ends.
        assert!(discards_of(&events).len() <= 1, "drop {dropped}");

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

// mark_loss never emits: a gap at a frame start only switches to hunting, and
// the discard is reported once, when the next delimiter ends the hunt.
#[test]
fn loss_at_frame_start_is_reported_at_resync() {
    let frames = [random(1), smooth_noise(2)];
    let bytes = encode_stream(&frames);
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.mark_loss(BITS_PER_CHUNK);

    assert!(events.is_empty());
    assert!(decoder.is_hunting());

    decoder.push_chunk(&bytes, &mut events);

    assert_discard_then_frame(&events, DiscardReason::Loss, &frames[1]);
}

// A loss in the middle of a frame is reported exactly once, at resync; a second
// loss while hunting extends the span but adds no event.
#[test]
fn loss_mid_frame_is_reported_once_at_resync() {
    let bytes = encode_stream(&[random(7)]);
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.push_chunk(&bytes[..CHUNK_BYTES], &mut events);
    assert!(!decoder.is_hunting());

    decoder.mark_loss(BITS_PER_CHUNK);
    decoder.mark_loss(BITS_PER_CHUNK);

    assert!(events.is_empty(), "nothing is reported before the resync");
    assert!(decoder.is_hunting());

    decoder.push_chunk(&bytes[CHUNK_BYTES..], &mut events);

    assert_eq!(discards_of(&events), vec![(DiscardReason::Loss, 1)]);
}

// Hunting consumes arbitrary bits silently and syncs after the delimiter, so
// the following frame decodes.
#[test]
fn hunting_skips_garbage_then_decodes_next_frame() {
    let frames = vec![random(11), smooth_noise(12)];
    let bytes = encode_stream(&frames);

    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.mark_loss(BITS_PER_CHUNK);
    decoder.push_chunk(&bytes, &mut events);

    // The first frame is skipped while hunting; only the second decodes.
    let got = frames_of(events);
    assert_eq!(got[0], expected(&frames)[1]);
}

// An escape word whose value is 1..=8 is invalid (those values are Rice coded);
// the frame is discarded and the decoder recovers on the following frame.
#[test]
fn bad_escape_value_is_discarded() {
    let mut prefix = Vec::new();
    push_bits(&mut prefix, 0, 9);
    push_bits(&mut prefix, 5, 7);

    let frames = [random(1), smooth_noise(2)];
    let events = decode_prefixed(&prefix, &frames);

    assert_discard_then_frame(&events, DiscardReason::BadEscape, &frames[1]);
}

// Escape values above the largest zigzag value (76) are invalid as well, for
// every value up to the 7-bit maximum.
#[test]
fn escape_value_above_max_zigzag_is_discarded() {
    for value in [77, 100, 127] {
        let mut prefix = Vec::new();
        push_bits(&mut prefix, value, ESCAPE_BITS);

        let frames = [random(5), smooth_noise(6)];
        let events = decode_prefixed(&prefix, &frames);

        assert_discard_then_frame(&events, DiscardReason::BadEscape, &frames[1]);
    }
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
    // 100 zero residuals, each a single one bit with K = 0.
    for _ in 0..100 {
        push_bits(&mut prefix, 1, 1);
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

// A frame that ends with the long delimiter 0x0000 0x0000 0x0001 (the FPGA saw
// a sensor line of the wrong length) is dropped as SensorLine, complete or
// not, and the delimiter keeps sync, so the next frame decodes at once.
#[test]
fn long_delimiter_drops_the_frame_and_keeps_sync() {
    for pixels in [codec::FRAME_PIXELS, codec::FRAME_PIXELS - 1, 100] {
        let mut prefix = Vec::new();
        // Zero residuals, each a single one bit with K = 0.
        for _ in 0..pixels {
            push_bits(&mut prefix, 1, 1);
        }
        push_bits(&mut prefix, 0, ESCAPE_BITS);
        push_bits(&mut prefix, 0, ESCAPE_BITS);
        push_bits(&mut prefix, 1, ESCAPE_BITS);

        let frames = [smooth_noise(9)];
        let events = decode_prefixed(&prefix, &frames);

        assert_discard_then_frame(&events, DiscardReason::SensorLine, &frames[0]);
    }
}

// A long delimiter whose third word is not 0x0001 is a bad delimiter and hunts.
#[test]
fn long_delimiter_with_a_bad_third_word_is_discarded() {
    let mut prefix = Vec::new();
    push_bits(&mut prefix, 0, ESCAPE_BITS);
    push_bits(&mut prefix, 0, ESCAPE_BITS);
    push_bits(&mut prefix, 2, ESCAPE_BITS);

    let frames = [random(12), smooth_noise(13)];
    let events = decode_prefixed(&prefix, &frames);

    assert_discard_then_frame(&events, DiscardReason::BadDelimiter, &frames[1]);
}

// A discard that starts a hunt waits for the resync, so a malformed frame and
// the content skipped after it are reported once, with the original reason and
// one frame's worth of span (the bad frame's start up to the next delimiter).
#[test]
fn malformed_discard_is_deferred_to_resync() {
    let warm: Vec<Pixels> = (0..4).map(|i| smooth_noise(60 + i)).collect();
    let frames = [smooth_noise(70), smooth_noise(71)];

    // A bad escape at a frame start, then the skipped frame and a good one.
    let mut prefix = Vec::new();
    push_bits(&mut prefix, 0, 9);
    push_bits(&mut prefix, 5, 7);

    let mut decoder = warmed(&warm);
    let mut events = Vec::new();

    decoder.push_chunk(&pack(&prefix), &mut events);

    assert!(events.is_empty(), "the discard waits for the resync");
    assert!(decoder.is_hunting());

    decoder.push_chunk(&encode_stream(&frames), &mut events);

    assert_discard_then_frame(&events, DiscardReason::BadEscape, &frames[1]);
    assert_eq!(discards_of(&events).len(), 1);
}

// A corrupted delimiter of 48 zeros must not resync at the following 0x0001:
// the zeros of the malformed frame do not count, so the frame behind them is
// skipped to its own delimiter instead of being decoded from the middle.
// (32 zeros and a one is the valid long delimiter of a bad frame.)
#[test]
fn zero_run_is_reset_when_a_malformed_frame_starts_a_hunt() {
    let mut prefix = Vec::new();
    push_bits(&mut prefix, 0, ESCAPE_BITS);
    push_bits(&mut prefix, 0, ESCAPE_BITS);
    push_bits(&mut prefix, 0, ESCAPE_BITS);
    push_bits(&mut prefix, 1, ESCAPE_BITS);

    let frames = [random(30), smooth_noise(31)];
    let events = decode_prefixed(&prefix, &frames);

    // Frame 0 is skipped, not decoded: only the discard and frame 1 remain.
    assert_discard_then_frame(&events, DiscardReason::BadDelimiter, &frames[1]);
    assert_eq!(frames_of(events).len(), 1, "only frame 1 decodes");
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
    decoder.mark_loss(BITS_PER_CHUNK);
    assert!(decoder.is_hunting());
    decoder.reset();
    assert!(!decoder.is_hunting());
}

// reset() drops a pending discard (nothing is reported for it later) but keeps
// the frame length history, which a gap right after the reset still uses.
#[test]
fn reset_drops_pending_discard_and_keeps_history() {
    let warm: Vec<Pixels> = (0..4).map(|i| smooth_noise(80 + i)).collect();
    let (_, ends) = encode_stream_with_ends(&warm);
    let frame_bits = ends[3] - ends[2];
    let fresh = [smooth_noise(90), smooth_noise(91)];

    let mut decoder = warmed(&warm);
    let mut events = Vec::new();

    // A pending discard is dropped: the fresh stream decodes with no report.
    decoder.mark_loss(BITS_PER_CHUNK);
    decoder.reset();
    decoder.push_chunk(&encode_stream(&fresh), &mut events);

    assert!(discards_of(&events).is_empty());
    assert_eq!(frames_of(events)[..2], expected(&fresh)[..]);

    // The kept history turns a gap of three frames into an estimate of about
    // three (plus the frame skipped up to the delimiter); with no history it
    // would be 1.
    let mut decoder = warmed(&warm);
    let mut events = Vec::new();

    decoder.mark_loss(3 * frame_bits);
    decoder.push_chunk(&encode_stream(&fresh), &mut events);

    let discards = discards_of(&events);
    assert!(
        (3..=5).contains(&discards[0].1),
        "estimate {} ignores the history",
        discards[0].1
    );
}

// The lost frames are estimated from the stream bits destroyed: with 14 frames
// of similar size and about three of them swallowed by a gap, the single
// report is within one of the number of frames that really did not decode.
#[test]
fn loss_estimate_counts_swallowed_frames() {
    let frames: Vec<Pixels> = (0..14).map(|i| smooth_noise(100 + i)).collect();
    let (bytes, ends) = encode_stream_with_ends(&frames);
    let want = expected(&frames);

    // The gap starts in the middle of frame 5 and ends in the middle of frame 8.
    let first = ((ends[4] + ends[5]) / 2 / BITS_PER_CHUNK) as usize;
    let last = ((ends[7] + ends[8]) / 2 / BITS_PER_CHUNK) as usize;

    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    for (index, chunk) in bytes.as_chunks::<CHUNK_BYTES>().0.iter().enumerate() {
        if index == first {
            decoder.mark_loss((last - first) as u64 * BITS_PER_CHUNK);
        }
        if !(first..last).contains(&index) {
            decoder.push_chunk(chunk, &mut events);
        }
    }

    let discards = discards_of(&events);
    let got = frames_of(events);
    let missing = want.iter().filter(|w| !got.contains(w)).count();

    assert!(missing >= 3, "the gap should swallow at least 3 frames");
    assert_eq!(discards.len(), 1, "one gap is one report");
    assert_eq!(discards[0].0, DiscardReason::Loss);
    assert!(
        discards[0].1.abs_diff(missing as u32) <= 1,
        "estimated {} frames, {missing} did not decode",
        discards[0].1
    );
}

// One chunk lost inside a frame body costs one frame, however large the chunk
// is compared with the frame.
#[test]
fn one_chunk_loss_inside_a_frame_is_one_frame() {
    let frames: Vec<Pixels> = (0..12).map(|i| smooth_noise(120 + i)).collect();
    let (bytes, ends) = encode_stream_with_ends(&frames);

    let victim = ((ends[5] + ends[6]) / 2 / BITS_PER_CHUNK) as usize;
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    for (index, chunk) in bytes.as_chunks::<CHUNK_BYTES>().0.iter().enumerate() {
        if index == victim {
            decoder.mark_loss(BITS_PER_CHUNK);
        } else {
            decoder.push_chunk(chunk, &mut events);
        }
    }

    assert_eq!(discards_of(&events), vec![(DiscardReason::Loss, 1)]);
}

// Before any frame has decoded there is no length to compare with, so even a
// huge gap is reported as one frame.
#[test]
fn loss_before_any_frame_is_one_frame() {
    let frames = [random(40), smooth_noise(41)];
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    decoder.mark_loss(100 * BITS_PER_CHUNK);
    decoder.push_chunk(&encode_stream(&frames), &mut events);

    assert_discard_then_frame(&events, DiscardReason::Loss, &frames[1]);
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

// The estimate never inflates an isolated loss: with smooth and noisy frames
// alternating, one chunk lost inside a noisy frame is still one frame, even
// though the frames decoded before it were much shorter.
#[test]
fn one_chunk_loss_in_a_noisy_frame_is_one_frame_with_mixed_content() {
    let frames: Vec<Pixels> = (0..12)
        .map(|i| {
            if i % 2 == 0 {
                smooth_noise(140 + i)
            } else {
                random(140 + i)
            }
        })
        .collect();
    let (bytes, ends) = encode_stream_with_ends(&frames);

    // The middle of noisy frame 7, long after the decoder has seen smooth ones.
    let victim = ((ends[6] + ends[7]) / 2 / BITS_PER_CHUNK) as usize;
    let mut decoder = StreamDecoder::new();
    let mut events = Vec::new();

    for (index, chunk) in bytes.as_chunks::<CHUNK_BYTES>().0.iter().enumerate() {
        if index == victim {
            decoder.mark_loss(BITS_PER_CHUNK);
        } else {
            decoder.push_chunk(chunk, &mut events);
        }
    }

    assert_eq!(discards_of(&events), vec![(DiscardReason::Loss, 1)]);
}
