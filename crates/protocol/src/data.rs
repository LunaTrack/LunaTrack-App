//! AG32 data record, version 2 (`spec/v2/DATA_RECORD.md`).
//!
//! Fields are read and written little-endian with `byteorder` over
//! [`std::io::Cursor`].

use std::io::{self, Cursor, Write};

use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};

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

/// Number of header bytes covered by the CRC (everything before the CRC field).
const CRC_COVERED_HEADER_BYTES: usize = 14;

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

/// Header fields exactly as found on the wire, before any validation.
struct RawHeader {
    magic: u16,
    version: u8,
    stream_id: u8,
    epoch: u16,
    flags: u16,
    sequence: u32,
    payload_len: u16,
    crc: u32,
}

impl RawHeader {
    /// Reads the 18 header bytes in wire order.
    fn read(cursor: &mut Cursor<&[u8]>) -> io::Result<Self> {
        Ok(Self {
            magic: cursor.read_u16::<LittleEndian>()?,
            version: cursor.read_u8()?,
            stream_id: cursor.read_u8()?,
            epoch: cursor.read_u16::<LittleEndian>()?,
            flags: cursor.read_u16::<LittleEndian>()?,
            sequence: cursor.read_u32::<LittleEndian>()?,
            payload_len: cursor.read_u16::<LittleEndian>()?,
            crc: cursor.read_u32::<LittleEndian>()?,
        })
    }
}

impl<'a> DataRecord<'a> {
    /// Validates and parses a datagram.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, DataError> {
        // The record has a fixed size, so the length check also guarantees every
        // read below succeeds; a short read is still mapped to `BadLength`.
        let record = <&[u8; RECORD_BYTES]>::try_from(bytes)
            .map_err(|_| DataError::BadLength(bytes.len()))?;
        let mut cursor = Cursor::new(&record[..]);
        let header = RawHeader::read(&mut cursor).map_err(|_| DataError::BadLength(bytes.len()))?;

        // Field checks run in the order the spec lists them, so the first
        // failure reported is deterministic.
        if header.magic != MAGIC {
            return Err(DataError::BadMagic(header.magic));
        }
        if header.version != VERSION {
            return Err(DataError::BadVersion(header.version));
        }
        if header.stream_id >= STREAM_COUNT {
            return Err(DataError::BadStream(header.stream_id));
        }
        if header.flags != 0 {
            return Err(DataError::ReservedFlags(header.flags));
        }
        if usize::from(header.payload_len) != PAYLOAD_BYTES {
            return Err(DataError::BadPayloadLength(header.payload_len));
        }

        // The CRC covers the header before the CRC field, then the payload.
        let mut crc = Crc32::new();
        crc.update(&record[..CRC_COVERED_HEADER_BYTES]);
        crc.update(&record[HEADER_BYTES..]);
        let actual = crc.finish();
        if header.crc != actual {
            return Err(DataError::BadCrc {
                expected: header.crc,
                actual,
            });
        }

        // Borrow the payload straight from the datagram instead of copying it.
        let payload = <&[u8; PAYLOAD_BYTES]>::try_from(&bytes[HEADER_BYTES..])
            .map_err(|_| DataError::BadLength(bytes.len()))?;

        Ok(Self {
            stream_id: header.stream_id,
            epoch: header.epoch,
            sequence: header.sequence,
            payload,
        })
    }
}

/// Writes a record into `out`. Fails only if `out` is too small.
fn write_record(
    out: &mut [u8; RECORD_BYTES],
    stream_id: u8,
    epoch: u16,
    sequence: u32,
    payload: &[u8; PAYLOAD_BYTES],
) -> io::Result<()> {
    let mut cursor = Cursor::new(&mut out[..]);

    // Header fields up to, but not including, the CRC.
    cursor.write_u16::<LittleEndian>(MAGIC)?;
    cursor.write_u8(VERSION)?;
    cursor.write_u8(stream_id)?;
    cursor.write_u16::<LittleEndian>(epoch)?;
    // The reserved flags are zero.
    cursor.write_u16::<LittleEndian>(0)?;
    cursor.write_u32::<LittleEndian>(sequence)?;
    cursor.write_u16::<LittleEndian>(PAYLOAD_BYTES as u16)?;

    // The CRC covers the header written so far plus the payload.
    let mut crc = Crc32::new();
    crc.update(&cursor.get_ref()[..CRC_COVERED_HEADER_BYTES]);
    crc.update(payload);
    cursor.write_u32::<LittleEndian>(crc.finish())?;

    cursor.write_all(payload)
}

/// Serializes a record, computing the CRC.
pub fn encode_record(
    stream_id: u8,
    epoch: u16,
    sequence: u32,
    payload: &[u8; PAYLOAD_BYTES],
) -> [u8; RECORD_BYTES] {
    let mut out = [0u8; RECORD_BYTES];

    // The buffer is exactly one record long, so the writes cannot run out of space.
    write_record(&mut out, stream_id, epoch, sequence, payload)
        .expect("a RECORD_BYTES buffer holds a whole record");

    out
}
