//! The record stream of the stored logs (`LOG_READ`, `LOG_DATA`), defined in
//! the HDL repository's `docs/DIAGNOSTIC_LOGS.md`, "Record format".
//!
//! Every record starts with its length (u16, header included), its kind and a
//! zero byte. A reader skips a kind it does not know by its length, so the C5
//! can add kinds later.

use byteorder::{ByteOrder, LittleEndian};

use super::bodies::{LogLevel, LogSource};
use super::types::DeviceId;

/// Bytes of the record header.
pub const RECORD_HEADER_BYTES: usize = 4;

/// One record of a stored log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogRecord {
    /// A log line, as whole as the C5 kept it.
    Line {
        /// Source uptime, milliseconds.
        uptime_ms: u32,
        /// Chip that logged the line; `None` for a value this crate does not know.
        source: Option<LogSource>,
        /// Level; `None` for a value this crate does not know.
        level: Option<LogLevel>,
        /// Lines the source dropped before this one.
        dropped: u16,
        /// The text, decoded lossily: a cut line may end inside a character.
        text: String,
    },

    /// The start of a boot.
    Boot {
        /// The boot number, which names the boot for good.
        boot_number: u32,
        /// C5 reset reason (`esp_reset_reason_t`).
        reset_reason: u8,
        /// Whether this boot is recorded to flash.
        recorded: bool,
        /// C5 firmware identity.
        c5_identity: String,
        /// AG32 firmware identity, empty when not known yet.
        ag32_identity: String,
        /// Device id.
        device_id: DeviceId,
    },

    /// A recorded fault.
    Fault {
        /// Boot the fault belongs to; for a panic, the boot that died.
        boot_number: u32,
        /// Uptime of that boot, milliseconds; 0 when not known.
        uptime_ms: u32,
        /// Fault code ([`FaultCode`](super::bodies::FaultCode)).
        code: u8,
        /// Reset reason of the boot that recorded it.
        reset_reason: u8,
        /// Panic program counter, or 0.
        pc: u32,
        /// Panic `mcause`, or 0.
        cause: u32,
        /// Panic `mtval`, or 0.
        value: u32,
        /// C5 firmware identity of that boot.
        c5_identity: String,
    },

    /// Records lost at this point.
    Gap {
        /// Lines lost, 0 when not known.
        lines: u32,
        /// Bytes lost.
        bytes: u32,
    },

    /// A kind this crate does not know.
    Unknown {
        /// The kind.
        kind: u8,
        /// The bytes after the header.
        body: Vec<u8>,
    },
}

/// Splits a record stream into records. Returns them and the bytes they used;
/// a record cut at the end of `stream` stays unparsed, so the caller can join
/// the next chunk to it.
pub fn parse_records(stream: &[u8]) -> (Vec<LogRecord>, usize) {
    let mut records = Vec::new();
    let mut used = 0;

    while stream.len() - used >= RECORD_HEADER_BYTES {
        let length = usize::from(LittleEndian::read_u16(&stream[used..]));

        // A length below the header is damage, not a record; stop there.
        if length < RECORD_HEADER_BYTES || used + length > stream.len() {
            break;
        }

        let kind = stream[used + 2];
        let body = &stream[used + RECORD_HEADER_BYTES..used + length];

        records.push(parse_record(kind, body));
        used += length;
    }

    (records, used)
}

/// One record from its kind and body; a body too short for its kind becomes
/// [`LogRecord::Unknown`].
fn parse_record(kind: u8, body: &[u8]) -> LogRecord {
    let parsed = match kind {
        1 => parse_line(body),
        2 => parse_boot(body),
        3 => parse_fault(body),
        4 => parse_gap(body),
        _ => None,
    };

    parsed.unwrap_or_else(|| LogRecord::Unknown {
        kind,
        body: body.to_vec(),
    })
}

fn parse_line(body: &[u8]) -> Option<LogRecord> {
    // uptime u32, source u8, level u8, dropped u16, text.
    let fixed = body.get(..8)?;

    Some(LogRecord::Line {
        uptime_ms: LittleEndian::read_u32(fixed),
        source: LogSource::try_from(fixed[4]).ok(),
        level: LogLevel::try_from(fixed[5]).ok(),
        dropped: LittleEndian::read_u16(&fixed[6..]),
        text: String::from_utf8_lossy(&body[8..]).into_owned(),
    })
}

fn parse_boot(body: &[u8]) -> Option<LogRecord> {
    // boot u32, reset reason u8, flags u8, zero u16, two strings, device id.
    let fixed = body.get(..8)?;
    let (c5_identity, rest) = short_string(&body[8..])?;
    let (ag32_identity, rest) = short_string(rest)?;

    Some(LogRecord::Boot {
        boot_number: LittleEndian::read_u32(fixed),
        reset_reason: fixed[4],
        recorded: fixed[5] & 0x01 != 0,
        c5_identity,
        ag32_identity,
        device_id: DeviceId(rest.get(..8)?.try_into().ok()?),
    })
}

fn parse_fault(body: &[u8]) -> Option<LogRecord> {
    // boot u32, uptime u32, code u8, reset reason u8, zero u16, pc, cause,
    // value, identity string.
    let fixed = body.get(..24)?;
    let (c5_identity, _) = short_string(&body[24..])?;

    Some(LogRecord::Fault {
        boot_number: LittleEndian::read_u32(fixed),
        uptime_ms: LittleEndian::read_u32(&fixed[4..]),
        code: fixed[8],
        reset_reason: fixed[9],
        pc: LittleEndian::read_u32(&fixed[12..]),
        cause: LittleEndian::read_u32(&fixed[16..]),
        value: LittleEndian::read_u32(&fixed[20..]),
        c5_identity,
    })
}

fn parse_gap(body: &[u8]) -> Option<LogRecord> {
    let fixed = body.get(..8)?;

    Some(LogRecord::Gap {
        lines: LittleEndian::read_u32(fixed),
        bytes: LittleEndian::read_u32(&fixed[4..]),
    })
}

/// A one-byte length and that many bytes, decoded lossily, and what follows.
fn short_string(bytes: &[u8]) -> Option<(String, &[u8])> {
    let length = usize::from(*bytes.first()?);
    let text = bytes.get(1..1 + length)?;

    Some((
        String::from_utf8_lossy(text).into_owned(),
        &bytes[1 + length..],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A LINE record as the C5 writes it.
    fn line(uptime_ms: u32, text: &[u8]) -> Vec<u8> {
        let mut record = vec![0u8; 12];
        LittleEndian::write_u16(&mut record, (12 + text.len()) as u16);
        record[2] = 1;
        LittleEndian::write_u32(&mut record[4..], uptime_ms);
        record[8] = 1; // AG32
        record[9] = 1; // warning
        record.extend_from_slice(text);
        record
    }

    /// Records parse in order, and a record cut at the end is left for the
    /// next chunk.
    #[test]
    fn splits_whole_records_and_leaves_a_cut_one() {
        let mut stream = line(1000, b"first");
        stream.extend(line(2000, b"second"));
        let whole = stream.len();
        stream.extend_from_slice(&line(3000, b"third")[..7]);

        let (records, used) = parse_records(&stream);

        assert_eq!(used, whole);
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[1],
            LogRecord::Line {
                uptime_ms: 2000,
                source: Some(LogSource::Ag32),
                level: Some(LogLevel::Warning),
                dropped: 0,
                text: "second".into(),
            }
        );
    }

    /// A kind this crate does not know is skipped by its length, not fatal.
    #[test]
    fn keeps_unknown_kinds() {
        let mut stream = vec![6, 0, 9, 0, 0xAA, 0xBB];
        stream.extend(line(5, b"after"));

        let (records, used) = parse_records(&stream);

        assert_eq!(used, stream.len());
        assert_eq!(
            records[0],
            LogRecord::Unknown {
                kind: 9,
                body: vec![0xAA, 0xBB]
            }
        );
        assert!(matches!(&records[1], LogRecord::Line { text, .. } if text == "after"));
    }

    /// A FAULT record keeps the panic details and the identity of its boot.
    #[test]
    fn parses_a_fault() {
        let mut stream = vec![0u8; 28];
        stream[2] = 3;
        LittleEndian::write_u32(&mut stream[4..], 11);
        LittleEndian::write_u32(&mut stream[8..], 4567);
        stream[12] = 8;
        stream[13] = 4;
        LittleEndian::write_u32(&mut stream[16..], 0x4200_1234);
        LittleEndian::write_u32(&mut stream[20..], 2);
        stream.push(3);
        stream.extend_from_slice(b"abc");
        let length = stream.len() as u16;
        LittleEndian::write_u16(&mut stream, length);

        let (records, _) = parse_records(&stream);

        assert_eq!(
            records,
            vec![LogRecord::Fault {
                boot_number: 11,
                uptime_ms: 4567,
                code: 8,
                reset_reason: 4,
                pc: 0x4200_1234,
                cause: 2,
                value: 0,
                c5_identity: "abc".into(),
            }]
        );
    }
}
