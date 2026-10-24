//! Loopback stand-in for the C5 hw-test firmware, to try the receiver without
//! the board: waits for a STREAM request on 127.0.0.1:47531, then sends three
//! encoded camera streams (a moving gradient per camera) at about 24 fps each.
//! The fourth second of stream 1 drops one record to show the decoder's loss
//! recovery.
//!
//!     cargo run --release --example fake_c5 -- [seconds]
//!     cargo run --release -p hw-test-receiver -- --c5 127.0.0.1 --seconds 6

use std::io;
use std::net::UdpSocket;
use std::thread;
use std::time::{Duration, Instant};

use codec::{FRAME_PIXELS, FRAME_SIZE, StreamEncoder};
use protocol::encode_record;

const FRAME_PERIOD: Duration = Duration::from_micros(41_667);
const EPOCH: u16 = 7;
const LOST_STREAM: usize = 1;
const LOST_FRAME: u32 = 96;

fn frame(stream: usize, index: u32) -> Box<[u8; FRAME_PIXELS]> {
    let mut pixels = Box::new([0u8; FRAME_PIXELS]);

    for (offset, pixel) in pixels.iter_mut().enumerate() {
        let (row, column) = (offset / FRAME_SIZE, offset % FRAME_SIZE);

        *pixel = (row + column * (stream + 1) + index as usize * 4) as u8;
    }

    pixels
}

fn main() -> io::Result<()> {
    let seconds: f64 = std::env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(5.0);

    let control = UdpSocket::bind("127.0.0.1:47531")?;
    let mut request = [0u8; 16];
    let (length, source) = control.recv_from(&mut request)?;

    if length != 7 || &request[..4] != b"FV2T" {
        return Err(io::Error::other("not a STREAM request"));
    }

    let target = (source.ip(), u16::from_le_bytes([request[5], request[6]]));
    let mut encoders: [StreamEncoder; 3] = Default::default();
    let mut sequences = [0u32; 3];
    let start = Instant::now();
    let mut sent = 0u64;

    println!("streaming to {}:{} for {seconds} s", target.0, target.1);

    for index in 0.. {
        if start.elapsed().as_secs_f64() >= seconds {
            break;
        }

        for (stream, encoder) in encoders.iter_mut().enumerate() {
            encoder.encode_frame(&frame(stream, index));

            for chunk in encoder.take_chunks() {
                let sequence = sequences[stream];

                sequences[stream] += 1;

                if stream == LOST_STREAM && index == LOST_FRAME {
                    continue;
                }

                control.send_to(
                    &encode_record(stream as u8, EPOCH, sequence, &chunk),
                    target,
                )?;
                sent += 1;
            }
        }

        // Keep the frame rate, so the receiver sees a camera-like stream.
        let due = FRAME_PERIOD * (index + 1);

        if let Some(wait) = due.checked_sub(start.elapsed()) {
            thread::sleep(wait);
        }
    }

    println!("sent {sent} records");
    Ok(())
}
