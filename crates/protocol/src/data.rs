//! AG32 data record, version 2 (`spec/v2/DATA_RECORD.md`).

use crate::crc::Crc32;

/// Record magic (`0xC532`, little-endian on the wire).
pub const MAGIC: u16 = 0xC532;
/// Data record version.
pub const VERSION: u8 = 2;
/// Header size in bytes.
pub const HEADER_BYTES: usize = 18;
/// Payload size in bytes.
pub const PAYLOAD_BYTES: usize = 1400;
/// Total record size in bytes.
pub const RECORD_BYTES: usize = HEADER_BYTES + PAYLOAD_BYTES;
/// Number of camera streams.
pub const STREAM_COUNT: u8 = 3;

/// Reasons a datagram is not a valid data record, in validation order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DataError {
    /// The datagram is not exactly [`RECORD_BYTES`] long.
    #[error("record length {0} is not {RECORD_BYTES}")]
    BadLength(usize),
    /// The magic does not match.
    #[error("bad magic {0:#06x}")]
    BadMagic(u16),
    /// The data version is not 2.
    #[error("unsupported data version {0}")]
    BadVersion(u8),
    /// The stream id is not 0-2.
    #[error("invalid stream id {0}")]
    BadStream(u8),
    /// The reserved flags are not zero.
    #[error("reserved flags {0:#06x} are nonzero")]
    ReservedFlags(u16),
    /// The payload length field is not 1400.
    #[error("payload length field {0} is not {PAYLOAD_BYTES}")]
    BadPayloadLength(u16),
    /// The CRC does not match.
    #[error("crc mismatch: expected {expected:#010x}, actual {actual:#010x}")]
    BadCrc {
        /// CRC carried in the header.
        expected: u32,
        /// CRC computed over the record.
        actual: u32,
    },
}

/// A validated data record borrowing its payload from the datagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataRecord<'a> {
    /// Stream id, 0-2.
    pub stream_id: u8,
    /// Capture epoch.
    pub epoch: u16,
    /// Per-stream sequence number.
    pub sequence: u32,
    /// Payload bytes.
    pub payload: &'a [u8; PAYLOAD_BYTES],
}

impl<'a> DataRecord<'a> {
    /// Validates and parses a datagram.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, DataError> {
        let record = <&[u8; RECORD_BYTES]>::try_from(bytes)
            .map_err(|_| DataError::BadLength(bytes.len()))?;
        let u16_at = |i: usize| u16::from_le_bytes([record[i], record[i + 1]]);
        let u32_at =
            |i: usize| u32::from_le_bytes([record[i], record[i + 1], record[i + 2], record[i + 3]]);
        let magic = u16_at(0);
        if magic != MAGIC {
            return Err(DataError::BadMagic(magic));
        }
        if record[2] != VERSION {
            return Err(DataError::BadVersion(record[2]));
        }
        let stream_id = record[3];
        if stream_id >= STREAM_COUNT {
            return Err(DataError::BadStream(stream_id));
        }
        let flags = u16_at(6);
        if flags != 0 {
            return Err(DataError::ReservedFlags(flags));
        }
        let payload_len = u16_at(12);
        if usize::from(payload_len) != PAYLOAD_BYTES {
            return Err(DataError::BadPayloadLength(payload_len));
        }
        let expected = u32_at(14);
        let mut crc = Crc32::new();
        crc.update(&record[..14]);
        crc.update(&record[HEADER_BYTES..]);
        let actual = crc.finish();
        if expected != actual {
            return Err(DataError::BadCrc { expected, actual });
        }
        let payload = <&[u8; PAYLOAD_BYTES]>::try_from(&bytes[HEADER_BYTES..])
            .map_err(|_| DataError::BadLength(bytes.len()))?;
        Ok(Self {
            stream_id,
            epoch: u16_at(4),
            sequence: u32_at(8),
            payload,
        })
    }
}

/// Serializes a record, computing the CRC.
pub fn encode_record(
    stream_id: u8,
    epoch: u16,
    sequence: u32,
    payload: &[u8; PAYLOAD_BYTES],
) -> [u8; RECORD_BYTES] {
    let mut out = [0u8; RECORD_BYTES];
    out[0..2].copy_from_slice(&MAGIC.to_le_bytes());
    out[2] = VERSION;
    out[3] = stream_id;
    out[4..6].copy_from_slice(&epoch.to_le_bytes());
    // Bytes 6..8 are the reserved flags, zero.
    out[8..12].copy_from_slice(&sequence.to_le_bytes());
    out[12..14].copy_from_slice(&(PAYLOAD_BYTES as u16).to_le_bytes());
    out[HEADER_BYTES..].copy_from_slice(payload);
    let mut crc = Crc32::new();
    crc.update(&out[..14]);
    crc.update(payload);
    out[14..18].copy_from_slice(&crc.finish().to_le_bytes());
    out
}
