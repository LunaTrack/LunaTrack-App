use protocol::data::{HEADER_BYTES, PAYLOAD_BYTES, RECORD_BYTES};
use protocol::{DataError, DataRecord, crc32_iso_hdlc, encode_record};

const GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../spec/v2/golden_vectors.json"
));

fn payload() -> [u8; PAYLOAD_BYTES] {
    std::array::from_fn(|i| (i % 256) as u8)
}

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

fn golden_record() -> [u8; RECORD_BYTES] {
    let g = golden();
    encode_record(g.stream_id, g.epoch, g.sequence, &payload())
}

/// Rewrites the CRC so a corrupted header field is the only defect.
fn refresh_crc(record: &mut [u8; RECORD_BYTES]) {
    let mut crc = protocol::Crc32::new();
    crc.update(&record[..14]);
    crc.update(&record[HEADER_BYTES..]);
    record[14..18].copy_from_slice(&crc.finish().to_le_bytes());
}

#[test]
fn crc_check_value() {
    assert_eq!(crc32_iso_hdlc(b"123456789"), 0xCBF4_3926);
    let mut crc = protocol::Crc32::new();
    crc.update(b"1234");
    crc.update(b"56789");
    assert_eq!(crc.finish(), 0xCBF4_3926);
}

#[test]
fn golden_header_and_crc() {
    let record = golden_record();
    assert_eq!(hex::encode(&record[..HEADER_BYTES]), golden().header_hex);
}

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

#[test]
fn rejects_wrong_length() {
    let bytes = golden_record();
    assert_eq!(
        DataRecord::parse(&bytes[..RECORD_BYTES - 1]),
        Err(DataError::BadLength(RECORD_BYTES - 1))
    );
    let mut long = bytes.to_vec();
    long.push(0);
    assert_eq!(
        DataRecord::parse(&long),
        Err(DataError::BadLength(RECORD_BYTES + 1))
    );
    assert_eq!(DataRecord::parse(&[]), Err(DataError::BadLength(0)));
}

#[test]
fn rejects_bad_magic() {
    let mut bytes = golden_record();
    bytes[0] ^= 0xFF;
    refresh_crc(&mut bytes);
    assert!(matches!(
        DataRecord::parse(&bytes),
        Err(DataError::BadMagic(_))
    ));
}

#[test]
fn rejects_bad_version() {
    let mut bytes = golden_record();
    bytes[2] = 1;
    refresh_crc(&mut bytes);
    assert_eq!(DataRecord::parse(&bytes), Err(DataError::BadVersion(1)));
}

#[test]
fn rejects_bad_stream() {
    let mut bytes = golden_record();
    bytes[3] = 3;
    refresh_crc(&mut bytes);
    assert_eq!(DataRecord::parse(&bytes), Err(DataError::BadStream(3)));
}

#[test]
fn rejects_reserved_flags_with_valid_crc() {
    let mut bytes = golden_record();
    bytes[6] = 1;
    refresh_crc(&mut bytes);
    assert_eq!(DataRecord::parse(&bytes), Err(DataError::ReservedFlags(1)));
}

#[test]
fn rejects_bad_payload_length() {
    let mut bytes = golden_record();
    bytes[12..14].copy_from_slice(&1399u16.to_le_bytes());
    refresh_crc(&mut bytes);
    assert_eq!(
        DataRecord::parse(&bytes),
        Err(DataError::BadPayloadLength(1399))
    );
}

#[test]
fn rejects_payload_bit_flip() {
    let mut bytes = golden_record();
    bytes[HEADER_BYTES + 100] ^= 0x01;
    match DataRecord::parse(&bytes) {
        Err(DataError::BadCrc { expected, actual }) => assert_ne!(expected, actual),
        other => panic!("expected BadCrc, got {other:?}"),
    }
}
