//! Checks of the K = 0 codeword layout: one-bit codes for zero residuals and the
//! smallest escape.

mod common;

use codec::{FRAME_PIXELS, StreamEncoder, reconstruct};
use common::*;

// A constant frame predicted from 128 has only zero residuals, so every pixel
// is the one-bit codeword and the stream is those bits plus the delimiter.
#[test]
fn constant_frame_is_one_bit_per_pixel_then_delimiter() {
    let frame = constant(128);
    let mut encoder = StreamEncoder::new();

    encoder.encode_frame(&frame);

    // 50176 pixels plus 32 delimiter bits is exactly 3138 halfwords, so every
    // bit is in the serialized output.
    let bits = bits_of(encoder.pending_bytes());
    assert_eq!(bits.len(), FRAME_PIXELS + 32);
    assert!(bits[..FRAME_PIXELS].iter().all(|&b| b == 1));

    let delimiter: String = bits[FRAME_PIXELS..]
        .iter()
        .map(|&b| char::from(b'0' + b))
        .collect();
    assert_eq!(delimiter, format!("{:016b}{:016b}", 0, 1));

    let decoded = frames_of(decode_pieces(
        &encode_stream(std::slice::from_ref(&frame)),
        2,
    ));
    assert_eq!(decoded[0].pixels, reconstruct(&frame));
    assert!(decoded[0].pixels.iter().all(|&p| p == 128));
}

// The first pixel has residual -26 against the predictor 128. That quantizes to
// q = -5, zigzag 9, the smallest escape, and reconstructs to 101. The rest of
// the frame is 101, which the decoder predicts exactly from its neighbours.
#[test]
fn smallest_escape_is_the_first_codeword() {
    let frame = make(|x, y| if x == 0 && y == 0 { 102 } else { 101 });
    let mut encoder = StreamEncoder::new();

    encoder.encode_frame(&frame);

    let bits = bits_of(encoder.pending_bytes());
    let first: String = bits[..16].iter().map(|&b| char::from(b'0' + b)).collect();
    assert_eq!(first, "0000000000001001");

    let decoded = frames_of(decode_pieces(
        &encode_stream(std::slice::from_ref(&frame)),
        2,
    ));
    assert_eq!(decoded[0].pixels, reconstruct(&frame));
    assert_eq!(decoded[0].pixels[0], 101);
}
