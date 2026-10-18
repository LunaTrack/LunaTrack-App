//! Frame message layout (see `facial_v2_pc_lib::frames`).

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use client::FrameUpdate;
use codec::FRAME_PIXELS;
use facial_v2_pc_lib::frames::{FRAME_HEADER_BYTES, FRAME_MESSAGE_BYTES, FrameHub, pack_frame};
use tauri::ipc::{Channel, InvokeResponseBody};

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

#[test]
fn unsubscribe_stops_delivery_and_resubscribe_resumes_it() {
    // Property: after unsubscribe no frame reaches the old channel, the
    // forwarder keeps draining, and a new subscription gets later frames.
    let (frames_tx, frames_rx) = mpsc::channel();
    let hub = FrameHub::start(frames_rx);

    let received = Arc::new(Mutex::new(Vec::<u64>::new()));
    let subscribe = |hub: &FrameHub| {
        let received = Arc::clone(&received);
        hub.subscribe(Channel::new(move |body| {
            if let InvokeResponseBody::Raw(bytes) = body {
                let index = u64::from_le_bytes(bytes[4..12].try_into().expect("8 bytes"));
                received.lock().expect("lock").push(index);
            }

            Ok(())
        }));
    };
    let wait_for = |expected: &[u64]| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && *received.lock().expect("lock") != expected {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*received.lock().expect("lock"), expected);
    };

    subscribe(&hub);
    frames_tx.send(sample(0, 1, 1)).expect("send");
    wait_for(&[1]);

    hub.unsubscribe();
    frames_tx.send(sample(0, 1, 2)).expect("send");

    // Give the forwarder time to consume and discard frame 2; it cannot be
    // observed directly, and resubscribing earlier would let it through.
    std::thread::sleep(Duration::from_millis(200));
    subscribe(&hub);
    frames_tx.send(sample(0, 1, 3)).expect("send");
    wait_for(&[1, 3]);
}
