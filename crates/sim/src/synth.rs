//! Deterministic synthetic camera content.

use codec::{FRAME_PIXELS, FRAME_SIZE};

/// Width and height of a frame as a signed number, for coordinate arithmetic.
const SIZE: i64 = FRAME_SIZE as i64;

/// Builds the synthetic frame of `stream` (0 to 2) at `frame_index`.
///
/// The content is a pure function of its arguments, so a test can rebuild the
/// expected frame and compare it with a decoded one through
/// [`codec::reconstruct`]. Each camera shows something different:
///
/// - stream 0: a diagonal gradient that scrolls and wraps (sharp edges force
///   escape codewords);
/// - stream 1: a bright disc moving across a vertical gradient;
/// - stream 2: moving vertical bars with a slow vertical shade.
///
/// A `stream` above 2 yields the stream 2 pattern.
pub fn synthetic_frame(stream: u8, frame_index: u64) -> Box<[u8; FRAME_PIXELS]> {
    // Only the position inside a repeating cycle matters, which keeps the
    // arithmetic far from overflow for any index.
    let t = i64::from((frame_index % 100_000) as u32);

    let mut pixels = vec![0u8; FRAME_PIXELS];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let x = (i % FRAME_SIZE) as i64;
        let y = (i / FRAME_SIZE) as i64;

        *pixel = match stream {
            0 => ((x + y) / 2 + 3 * t) as u8,
            1 => disc(x, y, t),
            _ => bars(x, y, t),
        };
    }

    // The length is fixed, so the conversion cannot fail; the fallback keeps
    // the function total without a panic path.
    pixels
        .into_boxed_slice()
        .try_into()
        .unwrap_or_else(|_| Box::new([0u8; FRAME_PIXELS]))
}

/// Disc of radius 30 bouncing horizontally over a vertical gradient.
fn disc(x: i64, y: i64, t: i64) -> u8 {
    // Triangle wave so the disc turns around at the frame edges.
    let span = SIZE - 60;
    let phase = (5 * t) % (2 * span);
    let cx = 30
        + if phase < span {
            phase
        } else {
            2 * span - phase
        };
    let cy = SIZE / 2 + (t % 40) - 20;

    let (dx, dy) = (x - cx, y - cy);
    if dx * dx + dy * dy <= 30 * 30 {
        220
    } else {
        (40 + y / 3) as u8
    }
}

/// Vertical bars 16 pixels wide that drift sideways.
fn bars(x: i64, y: i64, t: i64) -> u8 {
    let column = ((x + 3 * t) / 16) % 2;
    let base = if column == 0 { 50 } else { 190 };

    (base + y / 16) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    // Property: content is deterministic, differs per stream and moves with
    // the frame index.
    #[test]
    fn frames_are_deterministic_and_distinct() {
        let a0 = synthetic_frame(0, 3);
        let a1 = synthetic_frame(0, 3);
        let b = synthetic_frame(1, 3);
        let c = synthetic_frame(2, 3);
        let next = synthetic_frame(0, 4);

        assert_eq!(a0, a1);
        assert_ne!(a0, b);
        assert_ne!(b, c);
        assert_ne!(a0, next);
    }
}
