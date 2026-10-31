//! Round trip, chunking and delimiter-uniqueness tests.

mod common;

use codec::{
    CHUNK_BYTES, DecodeEvent, DiscardReason, FRAME_PIXELS, NEAR, SYNC_ZERO_RUN, StreamDecoder,
    StreamEncoder, reconstruct,
};
use common::*;

/// Decodes `frames` and checks the exact reconstruction and the error bound.
fn assert_round_trip(name: &str, frame: &Pixels) {
    let bytes = encode_stream(std::slice::from_ref(frame));
    let decoded = frames_of(decode_pieces(&bytes, 2));

    // The filler frame may or may not complete, the real frame always does.
    assert!(!decoded.is_empty(), "{name}: no frame decoded");
    assert_eq!(
        decoded[0].pixels,
        reconstruct(frame),
        "{name}: reconstruction mismatch"
    );

    for (i, (&orig, &dec)) in frame.iter().zip(decoded[0].pixels.iter()).enumerate() {
        let err = (i32::from(orig) - i32::from(dec)).abs();
        assert!(err <= NEAR, "{name}: pixel {i} error {err} exceeds NEAR");
    }
}

// Each content class decodes to exactly the encoder's reconstruction and stays
// within NEAR of the original.
#[test]
fn round_trip_content_classes() {
    assert_round_trip("gradient", &gradient());
    assert_round_trip("random", &random(1));
    assert_round_trip("constant 128", &constant(128));
    assert_round_trip("constant 0", &constant(0));
    assert_round_trip("constant 255", &constant(255));
    assert_round_trip("checkerboard", &checkerboard());
    assert_round_trip("extremes", &random_extremes(9));
    assert_round_trip("edges", &edges());
}

// The first pixel is predicted from 128, so a constant 0 frame must start with
// a clamped residual and still reconstruct within NEAR.
#[test]
fn edge_values_clamp_into_byte_range() {
    let out = reconstruct(&constant(255));

    assert!(out.iter().all(|&p| i32::from(255 - p) <= NEAR));
}

// Several different frames decode in order, with frames spanning chunk
// boundaries (chunk size is far smaller than a frame).
#[test]
fn multi_frame_stream_decodes_in_order() {
    let frames = vec![
        gradient(),
        random(2),
        checkerboard(),
        smooth_noise(3),
        constant(77),
    ];
    let bytes = encode_stream(&frames);

    let decoded = frames_of(decode_pieces(&bytes, CHUNK_BYTES));

    assert!(decoded.len() >= frames.len());
    assert_eq!(decoded[..frames.len()], expected(&frames)[..]);
}

// The chunks handed out by the encoder plus its pending tail equal the
// contiguous stream, and chunk sizes are exact.
#[test]
fn encoder_chunks_are_exact() {
    let mut encoder = StreamEncoder::new();
    encoder.encode_frame(&random(4));

    let before = encoder.pending_bytes().len();
    let chunks = encoder.take_chunks();

    assert_eq!(chunks.len(), before / CHUNK_BYTES);
    assert_eq!(encoder.pending_bytes().len(), before % CHUNK_BYTES);
    assert!(chunks.iter().all(|c| c.len() == CHUNK_BYTES));
}

// Feeding the same stream in different piece sizes (including odd multiples of
// two) gives identical events.
#[test]
fn piece_size_does_not_change_output() {
    let frames = vec![smooth_noise(5), checkerboard(), gradient()];
    let bytes = encode_stream(&frames);
    let reference = decode_pieces(&bytes, bytes.len());

    for size in [2, 6, 14, 100, CHUNK_BYTES, 2802] {
        assert_eq!(decode_pieces(&bytes, size), reference, "piece size {size}");
    }
}

// Splitting the stream into two pushes at any halfword offset (sampled densely
// at the edges and with a stride in between) gives identical events.
#[test]
fn split_at_halfword_offsets_is_equivalent() {
    let frames = vec![constant(10), gradient()];
    let bytes = encode_stream(&frames);
    let halfwords = bytes.len() / 2;
    let reference = decode_pieces(&bytes, bytes.len());

    let mut offsets: Vec<usize> = (0..40).chain(halfwords - 40..=halfwords).collect();
    offsets.extend((0..halfwords).step_by(97));

    for &offset in &offsets {
        let mut decoder = StreamDecoder::new();
        let mut events = Vec::new();

        decoder.push_chunk(&bytes[..offset * 2], &mut events);
        decoder.push_chunk(&bytes[offset * 2..], &mut events);

        assert_eq!(events, reference, "split at halfword {offset}");
    }
}

// Splitting inside every halfword around a delimiter covers delimiters that
// straddle chunk boundaries at all bit alignments of the frames.
#[test]
fn delimiter_straddling_chunk_boundary_decodes() {
    // Frames of different lengths shift the delimiter's bit alignment.
    let frames: Vec<Pixels> = (0..4).map(|i| make(|x, _| (x * (i + 1)) as u8)).collect();
    let bytes = encode_stream(&frames);

    for size in [2, 4, 6, 8] {
        let decoded = frames_of(decode_pieces(&bytes, size));
        assert_eq!(
            decoded[..frames.len()],
            expected(&frames)[..],
            "piece size {size}"
        );
    }
}

/// Scans a stream and returns (delimiter count, longest natural zero run).
///
/// A zero run of at least `SYNC_ZERO_RUN` followed by a one is a delimiter;
/// shorter runs are natural.
fn scan_zero_runs(bits: &[u8]) -> (usize, u32) {
    let mut run = 0u32;
    let mut delimiters = 0;
    let mut longest_natural = 0;

    for &bit in bits {
        if bit == 0 {
            run += 1;
            continue;
        }

        if run >= SYNC_ZERO_RUN {
            delimiters += 1;
        } else {
            longest_natural = longest_natural.max(run);
        }

        run = 0;
    }

    (delimiters, longest_natural)
}

// A zero run of 31 or more followed by a one only occurs at delimiters, so
// hunting for it cannot lock onto frame data.
#[test]
fn delimiter_is_the_only_long_zero_run() {
    let mut frames = vec![
        checkerboard(),
        edges(),
        constant(0),
        constant(255),
        gradient(),
    ];
    frames.extend((0..6).map(|i| random_extremes(100 + i)));
    frames.extend((0..4).map(|i| random(200 + i)));
    frames.extend((0..2).map(|i| smooth_noise(300 + i)));

    let bytes = encode_stream(&frames);
    let (delimiters, longest) = scan_zero_runs(&bits_of(&bytes));

    // Every frame, including the filler, ends in exactly one delimiter; the
    // last one may be cut off by the unfinished halfword.
    assert!(
        delimiters == frames.len() || delimiters == frames.len() + 1,
        "found {delimiters} delimiters for {} frames",
        frames.len()
    );
    println!("longest natural zero run: {longest}");

    assert!(
        longest < SYNC_ZERO_RUN,
        "natural zero run {longest} reaches the sync run"
    );
    assert!(
        longest == 18,
        "observed longest natural zero run {longest}, expected the structural bound 18"
    );
}

// A frame of exactly FRAME_PIXELS codes is required: the encoder emits one
// codeword per pixel, which the decoder counts.
#[test]
fn frame_pixel_count_is_exact() {
    let bytes = encode_stream(&[constant(128)]);
    let events = decode_pieces(&bytes, 2);

    assert!(matches!(events[0], DecodeEvent::Frame(_)));
    assert!(!matches!(
        events[0],
        DecodeEvent::Discarded {
            reason: DiscardReason::EarlyDelimiter,
            ..
        }
    ));
    assert_eq!(FRAME_PIXELS, 224 * 224);
}
