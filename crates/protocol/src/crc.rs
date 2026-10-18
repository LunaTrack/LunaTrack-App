//! CRC-32/ISO-HDLC (reflected polynomial `0xEDB88320`, init and xorout `0xFFFFFFFF`).

/// Lookup table, computed at compile time.
const TABLE: [u32; 256] = build_table();

/// Builds the byte-at-a-time table for the reflected polynomial.
const fn build_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;

    while i < 256 {
        // Shift the byte through eight bit steps, folding in the polynomial on each set low bit.
        let mut crc = i as u32;
        let mut bit = 0;

        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }

    table
}

/// Incremental CRC-32/ISO-HDLC calculator.
#[derive(Clone, Copy, Debug)]
pub struct Crc32 {
    state: u32,
}

impl Crc32 {
    /// Starts a new calculation.
    pub const fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    /// Feeds more bytes.
    pub fn update(&mut self, bytes: &[u8]) {
        // Table-driven: one lookup per input byte.
        for &byte in bytes {
            self.state = TABLE[usize::from((self.state as u8) ^ byte)] ^ (self.state >> 8);
        }
    }

    /// Returns the final CRC without consuming the calculator.
    pub const fn finish(&self) -> u32 {
        self.state ^ 0xFFFF_FFFF
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

/// One-shot CRC-32/ISO-HDLC.
pub fn crc32_iso_hdlc(bytes: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.update(bytes);

    crc.finish()
}
