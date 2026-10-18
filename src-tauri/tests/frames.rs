//! Frame message layout (see `facial_v2_pc_lib::frames`).

use client::FrameUpdate;
use codec::FRAME_PIXELS;
use facial_v2_pc_lib::frames::{FRAME_HEADER_BYTES, FRAME_MESSAGE_BYTES, pack_frame};

fn sample(stream: u8, epoch: u16, frame_index: u64) -> FrameUpdate {
    let mut pixels = Box::new([0u8; FRAME_PIXELS]);
    pixels[0] = 11;
    pixels[FRAME_PIXELS - 1] = 99;

    FrameUpdate {
        stream,
        epoch,
        frame_index,
        pixels,
    }
}

#[test]
fn packed_frame_has_the_documented_layout() {
    // Property: header fields sit at fixed little-endian offsets, followed by
    // the untouched pixels.
    let message = pack_frame(&sample(2, 0x0102, 0x0807_0605_0403_0201));

    assert_eq!(message.len(), FRAME_MESSAGE_BYTES);
    assert_eq!(message[0], 2);
    assert_eq!(message[1], 0);
    assert_eq!(&message[2..4], &[0x02, 0x01]);
    assert_eq!(&message[4..12], &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(message[FRAME_HEADER_BYTES], 11);
    assert_eq!(message[FRAME_MESSAGE_BYTES - 1], 99);
}

#[test]
fn header_size_keeps_pixels_word_aligned() {
    // Property: the frontend can alias the pixels from a 4-byte boundary.
    assert_eq!(FRAME_HEADER_BYTES % 4, 0);
    assert_eq!(FRAME_MESSAGE_BYTES, 12 + FRAME_PIXELS);
}
