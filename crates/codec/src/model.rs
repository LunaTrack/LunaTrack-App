//! Constants and the prediction/quantization model shared by the encoder and
//! the decoder.

/// Frame width and height in pixels. The camera must output 224 x 224.
pub const FRAME_SIZE: usize = 224;

/// Number of pixels in one frame.
pub const FRAME_PIXELS: usize = FRAME_SIZE * FRAME_SIZE;

/// Maximum absolute reconstruction error.
pub const NEAR: i32 = 3;

/// Signed width of the quantized residual.
pub const SQ_SIZE: u32 = 7;

/// Rice parameter: the number of low bits sent after the unary part. Zero
/// means a codeword is only the zigzag value in unary, with no remainder.
pub const K: u32 = 0;

/// Zigzag values below this are Rice coded; larger ones use the escape word.
pub const Q_THRESH: u32 = 16 - SQ_SIZE;

/// Width of the escape word and of each delimiter word, in bits.
pub const ESCAPE_BITS: u32 = 16;

/// First delimiter word.
pub const DELIMITER_FIRST_WORD: u16 = 0x0000;

/// Second delimiter word. A frame the FPGA flagged bad (a sensor line of the
/// wrong length) ends with the long delimiter `0x0000 0x0000 0x0001` instead.
pub const DELIMITER_SECOND_WORD: u16 = 0x0001;

/// A run of at least this many zero bits followed by a one only occurs at a
/// delimiter: the delimiter itself has 31, while the longest natural run is
/// 18 bits. A codeword can end in up to 6 zeros of an escape's value bits
/// (value 64), followed by the 12 leading zeros of escape 9, which is the
/// shortest escape. That is still far below the delimiter's 31.
pub const SYNC_ZERO_RUN: u32 = 31;

/// Payload size of one data record, which is also the chunk size.
pub const CHUNK_BYTES: usize = 1400;

/// Smallest zigzag value that is escape coded.
pub(crate) const ESCAPE_MIN: u32 = Q_THRESH << K;

/// Largest zigzag value a valid encoder produces: |q| = 38 for the largest
/// residual (255), and zigzag 2 * 38 for positive q.
pub(crate) const MAX_ZIGZAG: u32 = 76;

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

/// Reconstruction offset of quantized magnitude `magnitude`, which is 0, 3, 7
/// and then `7 * magnitude - 8`.
///
/// The quantizer bins, by residual magnitude `m`, are:
///
/// - `|q| = 0`: `m` in 0 to 1, offset 0.
/// - `|q| = 1`: `m` in 2 to 4, offset 3.
/// - `|q| = 2`: `m` in 5 to 9, offset 7.
/// - `|q| >= 3`: `m` in `7 * |q| - 11` to `7 * |q| - 5`, offset `7 * |q| - 8`.
///
/// Each offset sits at the middle of its bin, so the error is at most 1 for
/// `|q| <= 1`, at most 2 for `|q| == 2` and at most [`NEAR`] otherwise.
pub(crate) fn offset(magnitude: i32) -> i32 {
    match magnitude {
        0 => 0,
        1 => 3,
        2 => 7,
        _ => 7 * magnitude - 8,
    }
}

/// Near-lossless quantization of pixel `x` against predictor `p`.
///
/// Returns the quantized residual and the reconstructed pixel. The sign of `q`
/// is the sign of the residual, and `q` is 0 for a residual of magnitude 0 or 1.
pub(crate) fn quantize(x: u8, p: i32) -> (i32, u8) {
    let residual = i32::from(x) - p;

    // The bin edges of the table on `offset`, written out.
    let magnitude = match residual.abs() {
        0..=1 => 0,
        2..=4 => 1,
        5..=9 => 2,
        m => (m + 11) / 7,
    };
    let q = if residual < 0 { -magnitude } else { magnitude };

    (q, reconstruct_pixel(p, q))
}

/// Reconstruction from predictor and quantized residual (decoder arithmetic).
pub(crate) fn reconstruct_pixel(p: i32, q: i32) -> u8 {
    let step = offset(q.abs());
    let signed = if q < 0 { -step } else { step };

    // The clamp keeps the value within a byte, so the cast cannot truncate.
    (p + signed).clamp(0, 255) as u8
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Inclusive residual magnitude range of quantized magnitude `q`.
    fn bin(q: i32) -> (i32, i32) {
        match q {
            0 => (0, 1),
            1 => (2, 4),
            2 => (5, 9),
            _ => (7 * q - 11, 7 * q - 5),
        }
    }

    /// Largest residual magnitude, from pixels 0 and 255.
    const MAX_MAGNITUDE: i32 = 255;

    /// Largest quantized magnitude, the bin that holds residual 255.
    const MAX_Q: i32 = 38;

    #[test]
    fn bins_partition_every_residual_magnitude() {
        for m in 0..=MAX_MAGNITUDE {
            let owners: Vec<i32> = (0..=MAX_Q)
                .filter(|&q| {
                    let (lo, hi) = bin(q);
                    lo <= m && m <= hi
                })
                .collect();

            assert_eq!(owners.len(), 1, "magnitude {m} is in bins {owners:?}");
        }

        assert!(bin(MAX_Q).1 >= MAX_MAGNITUDE);
    }

    #[test]
    fn offsets_match_the_table() {
        let small: Vec<i32> = (0..=4).map(offset).collect();

        assert_eq!(small, vec![0, 3, 7, 13, 20]);
        assert_eq!(offset(MAX_Q), 258);
    }

    #[test]
    fn quantizer_bins_and_error_bounds_hold_for_every_pixel_and_predictor() {
        for x in 0..=255u8 {
            for p in 0..=255 {
                let residual = i32::from(x) - p;
                let (q, recon) = quantize(x, p);
                let magnitude = q.abs();

                // The bin of |residual| is the one that produced |q|.
                let (lo, hi) = bin(magnitude);
                assert!(
                    lo <= residual.abs() && residual.abs() <= hi,
                    "x {x} p {p}: q {q} does not own residual {residual}"
                );

                // The sign follows the residual, and q is 0 only for the zero bin.
                if q != 0 {
                    assert_eq!(q.signum(), residual.signum(), "x {x} p {p}");
                } else {
                    assert!(residual.abs() <= 1, "x {x} p {p}");
                }

                // Clamping only moves the reconstruction towards x, so the
                // per-bin bounds hold for clamped values too.
                let bound = match magnitude {
                    0..=1 => 1,
                    2 => 2,
                    _ => NEAR,
                };
                let err = (i32::from(x) - i32::from(recon)).abs();

                assert!(err <= bound, "x {x} p {p}: error {err} exceeds {bound}");
                assert!(err <= NEAR, "x {x} p {p}: error {err} exceeds NEAR");
            }
        }
    }

    #[test]
    fn clamped_reconstructions_stay_in_the_byte_range() {
        assert_eq!(quantize(0, 2), (-1, 0));
        assert_eq!(quantize(255, 253), (1, 255));
        assert_eq!(quantize(255, 0), (38, 255));
        assert_eq!(quantize(0, 255), (-38, 0));
    }

    #[test]
    fn zigzag_round_trips_and_is_bounded() {
        for q in -MAX_Q..=MAX_Q {
            assert_eq!(unzigzag(zigzag(q)), q);
        }

        assert_eq!(zigzag(MAX_Q), MAX_ZIGZAG);
    }
}
