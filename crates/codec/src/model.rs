//! Constants and the prediction/quantization model shared by the encoder and
//! the decoder.

/// Frame width and height in pixels. The camera must output 224 x 224.
pub const FRAME_SIZE: usize = 224;

/// Number of pixels in one frame.
pub const FRAME_PIXELS: usize = FRAME_SIZE * FRAME_SIZE;

/// Maximum absolute reconstruction error.
pub const NEAR: i32 = 3;

/// Quantizer step, `2 * NEAR + 1`.
pub const NEAR_DENOM: i32 = 2 * NEAR + 1;

/// Signed width of the quantized residual.
pub const SQ_SIZE: u32 = 7;

/// Rice parameter: the number of low bits sent after the unary part.
pub const K: u32 = 1;

/// Quotients below this are Rice coded; larger ones use the escape word.
pub const Q_THRESH: u32 = 16 - SQ_SIZE;

/// Width of the escape word and of each delimiter word, in bits.
pub const ESCAPE_BITS: u32 = 16;

/// First delimiter word.
pub const DELIMITER_FIRST_WORD: u16 = 0x0000;

/// Second delimiter word.
pub const DELIMITER_SECOND_WORD: u16 = 0x0001;

/// A run of at least this many zero bits followed by a one only occurs at a
/// delimiter: the delimiter itself has 31, while the longest natural run is
/// 17 bits.
pub const SYNC_ZERO_RUN: u32 = 31;

/// Payload size of one data record, which is also the chunk size.
pub const CHUNK_BYTES: usize = 1400;

/// Smallest zigzag value that is escape coded.
pub(crate) const ESCAPE_MIN: u32 = Q_THRESH << K;

const _: () = assert!(
    K >= 1,
    "the decoder state machine assumes at least one remainder bit"
);

/// Reconstructed pixel predicted from its causal neighbours (MED / LOCO-I).
///
/// `pos` is the row-major index of the pixel being predicted; `recon` holds the
/// already reconstructed pixels before it.
pub(crate) fn predict(recon: &[u8], pos: usize) -> i32 {
    let x = pos % FRAME_SIZE;
    let y = pos / FRAME_SIZE;

    // The first pixel has no neighbours, the first row only a left neighbour
    // and the first column only an upper one.
    if y == 0 {
        return if x == 0 {
            128
        } else {
            i32::from(recon[pos - 1])
        };
    }
    if x == 0 {
        return i32::from(recon[pos - FRAME_SIZE]);
    }

    let a = i32::from(recon[pos - 1]);
    let b = i32::from(recon[pos - FRAME_SIZE]);
    let c = i32::from(recon[pos - FRAME_SIZE - 1]);

    if c >= a.max(b) {
        a.min(b)
    } else if c <= a.min(b) {
        a.max(b)
    } else {
        a + b - c
    }
}

/// Near-lossless quantization of pixel `x` against predictor `p`.
///
/// Returns the quantized residual and the reconstructed pixel.
pub(crate) fn quantize(x: u8, p: i32) -> (i32, u8) {
    let residual = i32::from(x) - p;
    let magnitude = (residual.abs() + NEAR) / NEAR_DENOM;
    let q = if residual < 0 { -magnitude } else { magnitude };

    (q, reconstruct_pixel(p, q))
}

/// Reconstruction from predictor and quantized residual (decoder arithmetic).
pub(crate) fn reconstruct_pixel(p: i32, q: i32) -> u8 {
    // The clamp keeps the value within a byte, so the cast cannot truncate.
    (p + q * NEAR_DENOM).clamp(0, 255) as u8
}

/// Zigzag map of a signed residual: 0, -1, 1, -2, ... becomes 0, 1, 2, 3, ...
pub(crate) fn zigzag(q: i32) -> u32 {
    if q >= 0 {
        2 * q as u32
    } else {
        (-2 * q - 1) as u32
    }
}

/// Inverse of [`zigzag`].
pub(crate) fn unzigzag(z: u32) -> i32 {
    if z & 1 == 0 {
        (z >> 1) as i32
    } else {
        -(((z + 1) >> 1) as i32)
    }
}
