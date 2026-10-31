//! Reference encoder, ported from `codec_reference.hpp`.

use crate::model::{
    CHUNK_BYTES, DELIMITER_FIRST_WORD, DELIMITER_SECOND_WORD, ESCAPE_BITS, FRAME_PIXELS, K,
    Q_THRESH, predict, quantize, zigzag,
};

/// Quantizes a frame in raster order, calling `sink` with every residual.
///
/// Returns the reconstruction, which the decoder reproduces exactly.
fn quantize_frame(
    pixels: &[u8; FRAME_PIXELS],
    mut sink: impl FnMut(i32),
) -> Box<[u8; FRAME_PIXELS]> {
    let mut recon = Box::new([0u8; FRAME_PIXELS]);

    for (pos, &x) in pixels.iter().enumerate() {
        // Prediction uses reconstructed neighbours, never the originals.
        let p = predict(&recon[..], pos);
        let (q, r) = quantize(x, p);

        recon[pos] = r;
        sink(q);
    }

    recon
}

/// The reconstruction the decoder produces for `pixels`.
///
/// This is the encoder's own reconstruction, so a lossless transport yields
/// exactly these bytes, and each differs from the input by at most
/// [`NEAR`](crate::NEAR).
pub fn reconstruct(pixels: &[u8; FRAME_PIXELS]) -> Box<[u8; FRAME_PIXELS]> {
    quantize_frame(pixels, |_| {})
}

/// Encodes frames into the continuous per-camera bit stream.
///
/// Frames are appended back to back with no padding. Complete halfwords are
/// serialized little-endian and can be taken out in [`CHUNK_BYTES`] chunks.
#[derive(Debug, Default)]
pub struct StreamEncoder {
    /// Bits not yet forming a halfword, right aligned.
    acc: u32,

    /// Number of valid bits in `acc`, always below 16.
    acc_bits: u32,

    /// Serialized complete halfwords not yet handed out as chunks.
    out: Vec<u8>,

    /// Total bits ever appended, including those already taken.
    total_bits: u64,
}

impl StreamEncoder {
    /// Creates an encoder with an empty stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one frame (codewords followed by the delimiter) to the stream.
    pub fn encode_frame(&mut self, pixels: &[u8; FRAME_PIXELS]) {
        quantize_frame(pixels, |q| self.put_residual(q));

        // The delimiter marks the frame end and is the only frame boundary.
        self.put(u32::from(DELIMITER_FIRST_WORD), ESCAPE_BITS);
        self.put(u32::from(DELIMITER_SECOND_WORD), ESCAPE_BITS);
    }

    /// Removes and returns every complete chunk accumulated so far.
    ///
    /// Remaining data stays buffered and is visible through
    /// [`pending_bytes`](Self::pending_bytes).
    pub fn take_chunks(&mut self) -> Vec<[u8; CHUNK_BYTES]> {
        let count = self.out.len() / CHUNK_BYTES;
        let mut chunks = Vec::with_capacity(count);

        let (pieces, _) = self.out.as_chunks::<CHUNK_BYTES>();
        chunks.extend_from_slice(pieces);

        self.out.drain(..count * CHUNK_BYTES);

        chunks
    }

    /// Bytes of complete halfwords not yet returned as a chunk.
    ///
    /// Bits of an unfinished halfword are not included.
    pub fn pending_bytes(&self) -> &[u8] {
        &self.out
    }

    /// Total number of bits appended so far, including taken and unfinished ones.
    pub fn bits_written(&self) -> u64 {
        self.total_bits
    }

    /// Appends the Rice or escape codeword of a quantized residual.
    fn put_residual(&mut self, q: i32) {
        let z = zigzag(q);
        let quotient = z >> K;

        if quotient < Q_THRESH {
            // `quotient` zeros, a one, then the low K bits of the zigzag value.
            let low = z & ((1 << K) - 1);
            self.put((1 << K) | low, quotient + 1 + K);
        } else {
            // Escape: at least nine leading zeros, so it never looks like a code.
            self.put(z, ESCAPE_BITS);
        }
    }

    /// Appends the low `len` bits of `data`, MSB first.
    fn put(&mut self, data: u32, len: u32) {
        debug_assert!(len <= ESCAPE_BITS);

        let mut acc = (u64::from(self.acc) << len) | u64::from(data & ((1 << len) - 1));
        let mut bits = self.acc_bits + len;
        self.total_bits += u64::from(len);

        // Flush each completed halfword as [lo, hi]; the decoder reads it back
        // starting at bit 15.
        while bits >= 16 {
            let half = ((acc >> (bits - 16)) & 0xFFFF) as u16;
            self.out.extend_from_slice(&half.to_le_bytes());
            bits -= 16;
            acc &= (1 << bits) - 1;
        }

        self.acc = acc as u32;
        self.acc_bits = bits;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The codeword of residual `q` as a string of '0' and '1', MSB first.
    fn codeword(q: i32) -> String {
        let mut encoder = StreamEncoder::new();
        encoder.put_residual(q);

        // Complete halfwords are stored little-endian, the rest is in `acc`.
        let mut bits = String::new();
        for pair in encoder.out.as_chunks::<2>().0 {
            let half = u16::from_le_bytes(*pair);
            bits.extend(
                (0..16)
                    .rev()
                    .map(|s| if (half >> s) & 1 == 1 { '1' } else { '0' }),
            );
        }
        bits.extend((0..encoder.acc_bits).rev().map(|s| {
            if (encoder.acc >> s) & 1 == 1 {
                '1'
            } else {
                '0'
            }
        }));

        bits
    }

    // The codeword table of the reference model, with K = 0: z zeros and a one
    // below the escape threshold, the 16-bit zigzag value above it.
    #[test]
    fn codewords_match_the_reference_table() {
        let table = [
            (-5, "0000000000001001"),
            (-4, "00000001"),
            (-3, "000001"),
            (-2, "0001"),
            (-1, "01"),
            (0, "1"),
            (1, "001"),
            (2, "00001"),
            (3, "0000001"),
            (4, "000000001"),
            (5, "0000000000001010"),
            (38, "0000000001001100"),
        ];

        for (q, bits) in table {
            assert_eq!(codeword(q), bits, "residual q = {q}");
        }
    }
}
