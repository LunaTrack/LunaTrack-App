use protocol::data::{HEADER_BYTES, PAYLOAD_BYTES, RECORD_BYTES};
use protocol::{DataError, DataRecord, crc32_iso_hdlc, encode_record};

/// Golden header values shared with the other implementations.
const GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../spec/v2/golden_vectors.json"
));

/// The deterministic payload of the golden record: bytes counting up modulo 256.
fn payload() -> [u8; PAYLOAD_BYTES] {
    std::array::from_fn(|i| (i % 256) as u8)
}

/// Header values read from the golden vector file.
struct Golden {
    stream_id: u8,
    epoch: u16,
    sequence: u32,
    header_hex: String,
}

fn golden() -> Golden {
    let json: serde_json::Value = serde_json::from_str(GOLDEN).unwrap();
    let record = &json["record"];

    Golden {
        stream_id: record["stream_id"].as_u64().unwrap() as u8,
        epoch: record["capture_epoch"].as_u64().unwrap() as u16,
        sequence: record["sequence"].as_u64().unwrap() as u32,
        header_hex: record["header_hex"].as_str().unwrap().to_owned(),
    }
}

/// Encodes the golden record with this crate.
fn golden_record() -> [u8; RECORD_BYTES] {
    let g = golden();
    encode_record(g.stream_id, g.epoch, g.sequence, &payload())
}

/// Rewrites the CRC so a corrupted header field is the only defect.
fn refresh_crc(record: &mut [u8; RECORD_BYTES]) {
    // The CRC covers the 14 header bytes before the CRC field, then the payload.
    let mut crc = protocol::Crc32::new();
    crc.update(&record[..14]);
    crc.update(&record[HEADER_BYTES..]);
    record[14..18].copy_from_slice(&crc.finish().to_le_bytes());
}

// Checks CRC-32/ISO-HDLC against the standard check value.
#[test]
fn crc_check_value() {
    // One-shot over the standard check string.
    assert_eq!(crc32_iso_hdlc(b"123456789"), 0xCBF4_3926);

    // Incremental updates must give the same result as one shot.
    let mut crc = protocol::Crc32::new();
    crc.update(b"1234");
    crc.update(b"56789");
    assert_eq!(crc.finish(), 0xCBF4_3926);
}

// Checks the encoded header, including the CRC, against the golden header hex.
#[test]
fn golden_header_and_crc() {
    let record = golden_record();
    assert_eq!(hex::encode(&record[..HEADER_BYTES]), golden().header_hex);
}

// Checks that parsing an encoded record returns the original fields and payload.
#[test]
fn parse_round_trip() {
    let bytes = golden_record();
    let g = golden();

    let record = DataRecord::parse(&bytes).unwrap();

    assert_eq!(record.stream_id, g.stream_id);
    assert_eq!(record.epoch, g.epoch);
    assert_eq!(record.sequence, g.sequence);
    assert_eq!(record.payload, &payload());
}

// Checks that any length other than the fixed record size is `BadLength`.
#[test]
fn rejects_wrong_length() {
    let bytes = golden_record();

    // One byte short.
    assert_eq!(
        DataRecord::parse(&bytes[..RECORD_BYTES - 1]),
        Err(DataError::BadLength(RECORD_BYTES - 1))
    );

    // One byte long.
    let mut long = bytes.to_vec();
    long.push(0);
    assert_eq!(
        DataRecord::parse(&long),
        Err(DataError::BadLength(RECORD_BYTES + 1))
    );

    // Empty input.
    assert_eq!(DataRecord::parse(&[]), Err(DataError::BadLength(0)));
}

// Checks a wrong magic is `BadMagic` even when the CRC is valid.
#[test]
fn rejects_bad_magic() {
    let mut bytes = golden_record();
    bytes[0] ^= 0xFF;

    // Fix the CRC so only the magic is wrong.
    refresh_crc(&mut bytes);
    assert!(matches!(
        DataRecord::parse(&bytes),
        Err(DataError::BadMagic(_))
    ));
}

// Checks an unsupported version is `BadVersion` even when the CRC is valid.
#[test]
fn rejects_bad_version() {
    let mut bytes = golden_record();
    bytes[2] = 1;

    // Fix the CRC so only this field is wrong.
    refresh_crc(&mut bytes);
    assert_eq!(DataRecord::parse(&bytes), Err(DataError::BadVersion(1)));
}

// Checks a stream id outside 0-2 is `BadStream` even when the CRC is valid.
#[test]
fn rejects_bad_stream() {
    let mut bytes = golden_record();
    bytes[3] = 3;

    // Fix the CRC so only this field is wrong.
    refresh_crc(&mut bytes);
    assert_eq!(DataRecord::parse(&bytes), Err(DataError::BadStream(3)));
}

// Checks nonzero reserved flags are rejected even when the CRC is valid.
#[test]
fn rejects_reserved_flags_with_valid_crc() {
    let mut bytes = golden_record();
    bytes[6] = 1;

    // Fix the CRC so only this field is wrong.
    refresh_crc(&mut bytes);
    assert_eq!(DataRecord::parse(&bytes), Err(DataError::ReservedFlags(1)));
}

// Checks a payload length field other than 1400 is rejected even when the CRC is valid.
#[test]
fn rejects_bad_payload_length() {
    let mut bytes = golden_record();
    bytes[12..14].copy_from_slice(&1399u16.to_le_bytes());

    // Fix the CRC so only this field is wrong.
    refresh_crc(&mut bytes);
    assert_eq!(
        DataRecord::parse(&bytes),
        Err(DataError::BadPayloadLength(1399))
    );
}

// Checks a corrupted payload is caught by the CRC alone.
#[test]
fn rejects_payload_bit_flip() {
    let mut bytes = golden_record();
    bytes[HEADER_BYTES + 100] ^= 0x01;

    // The header is intact, so only the CRC can catch the flipped payload bit.
    match DataRecord::parse(&bytes) {
        Err(DataError::BadCrc { expected, actual }) => assert_ne!(expected, actual),
        other => panic!("expected BadCrc, got {other:?}"),
    }
}
