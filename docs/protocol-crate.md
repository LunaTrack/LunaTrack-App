# `protocol` crate: code review notes

A reviewer's guide to [`crates/protocol`](../crates/protocol), checked against
the vendored specs [`DATA_RECORD.md`](../spec/v2/DATA_RECORD.md),
[`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md) and
[`CONFIG_PARAMS.md`](../spec/v2/CONFIG_PARAMS.md) (provenance in
[`PROVENANCE.md`](../spec/PROVENANCE.md)). The crate follows control v2 as
amended on 2026-10-25, which the C5 firmware implements.

## Terminology

The **client** is the PC application and the **server** is the ESP32-C5.
`C2S` means client-to-server (PC to C5) and `S2C` means server-to-client
(C5 to PC). Type and function names use these terms (`C2S`, `S2C`,
`encode_c2s`, `decode_s2c`). Field names defined by the spec keep the device
names: `c5_nonce`, `pc_nonce` and `pc_name`.

## 1. Purpose and scope

The crate implements the AG32 data record v2 (parse, encode, and the C5's
optional AES-128-CTR encryption) and the PC-to-C5 UDP control protocol v2
(encode, decode, typed request and result bodies, trailer verification, key
derivation, replay window), plus per-stream reorder and loss tracking for
records (the sequencer).

- **Pure.** No I/O, no async. Callers own sockets, timers, retransmission and
  persistence ([`lib.rs`](../crates/protocol/src/lib.rs)).
- **Dependencies.** `aes` 0.9, `byteorder` 1.5, `ctr` 0.10, `hmac` 0.13,
  `sha2` 0.11 and `thiserror` 2.
  Tests also use `hex` 0.4 and `serde_json` 1.
- **Buffers.** Datagrams and records are read with `byteorder::ReadBytesExt`
  over `std::io::Cursor` and written with `WriteBytesExt` (to a `Vec<u8>` or a
  `Cursor<&mut [u8]>`). A short read on untrusted input maps to a typed error
  (`BadLength`, `TooShort` or `BadBody`), never a panic.
- **Decoding is separate from verification.** `decode_*` returns the raw trailer
  unchecked. Image decoding is out of scope; the payload is 1,400 raw bytes.
- **Not included.** Key storage, response caching, the C5's device, nonce and
  session-store checks (spec handshake step 3), and the source-endpoint and
  `conn_id` checks for session packets (spec validation step 5).

## 2. Module map

| File | Responsibility | Main public items |
| --- | --- | --- |
| [`lib.rs`](../crates/protocol/src/lib.rs) | Module declarations, re-exports | Everything below |
| [`crc.rs`](../crates/protocol/src/crc.rs) | CRC-32/ISO-HDLC | `Crc32`, `crc32_iso_hdlc` |
| [`data.rs`](../crates/protocol/src/data.rs) | Record layout, parse, encode, encryption | `DataRecord`, `DataError`, `encode_record`, `encrypt_record`, `decrypt_record`, constants |
| [`sequencer.rs`](../crates/protocol/src/sequencer.rs) | Per-stream reorder and loss tracking | `Sequencer`, `SequencerConfig`, `SequencerEvent`, `SequencerStats`, `PushOutcome` |
| [`control/types.rs`](../crates/protocol/src/control/types.rs) | Constants, enums, identifiers | `ControlType`, `ReasonCode`, `CaptureState`, `HandshakeMode`, `DeviceId`, `SessionId`, `Nonce`, `UnknownValue`, `FLAG_*` |
| [`control/summary.rs`](../crates/protocol/src/control/summary.rs) | One-line `Display` of `C2S` and `S2C` for logs | `impl Display`, 2 inline tests |
| [`control/codec.rs`](../crates/protocol/src/control/codec.rs) | Messages, encode, decode, verify | `C2S`, `S2C`, `RequestKind`, `Header`, `Decoded`, `Auth`, `ControlError`, `encode_*`, `decode_*`, `verify_*` |
| [`control/bodies.rs`](../crates/protocol/src/control/bodies.rs) | Typed request tails, `ACK` results, `LOG`, `EVENT`, `LOG_READ` and log chunks | `Configure`, `ConfigEntry`, `ConfigOp`, `capture_param`, `device_param`, `DeviceAction`, `SessionList`, `StatusResult`, `DeviceInfo`, `UpdateBegin`, `UpdateTicket`, `UpdateStatus`, `UpdateState`, `UpdateError`, `LogLine`, `Event`, `FaultCode`, `LogArea`, `LogRead`, `LogChunk`, `FaultTest` |
| [`control/records.rs`](../crates/protocol/src/control/records.rs) | The record stream of the stored logs | `LogRecord`, `parse_records`, 3 inline tests |
| [`control/wire.rs`](../crates/protocol/src/control/wire.rs) | Little-endian body writer and reader (crate-private) | none |
| [`control/keys.rs`](../crates/protocol/src/control/keys.rs) | Key length check, HMAC derivations | `SessionKey`, `ConnKey`, `DataKey`, `KeyError`, `validate_device_key`, `derive_*_key` |
| [`control/replay.rs`](../crates/protocol/src/control/replay.rs) | 64-entry txid window | `ReplayWindow`, `ReplayVerdict` |

`control/mod.rs` only declares the control submodules.

## 3. Data records

[`data.rs`](../crates/protocol/src/data.rs) defines `MAGIC` (`0xC532`),
`VERSION` (2), `HEADER_BYTES` (18), `PAYLOAD_BYTES` (1400), `RECORD_BYTES`
(1418) and `STREAM_COUNT` (3). All multi-byte fields are little-endian.

### Parsing

`DataRecord::parse(&[u8])` returns a `DataRecord<'a>` whose `payload` borrows
from the datagram. Checks run in this order, and the first failure is returned:

1. Length is exactly 1418: `BadLength(len)`.
2. Magic matches: `BadMagic(u16)`.
3. Version byte is 2: `BadVersion(u8)`.
4. Stream id (byte 3) is below 3: `BadStream(u8)`.
5. Flags (bytes 6–7) are zero: `ReservedFlags(u16)`. An encrypted record is
   decrypted first (below), which clears its flag bit 0.
6. Payload length field (bytes 12–13) is 1400: `BadPayloadLength(u16)`.
7. CRC matches: `BadCrc { expected, actual }`.

The epoch and sequence are read but not validated. The header tests in
[`data_record.rs`](../crates/protocol/tests/data_record.rs) recompute the CRC
after corrupting a field, so the field check is the only defect.

### Encoding and CRC

`encode_record(stream_id, epoch, sequence, &payload)` returns the full
`[u8; 1418]` with the CRC filled in. It does not check `stream_id` (section 10).
`Crc32` is a `Copy` incremental calculator (`new`, `update(&mut self, &[u8])`,
and a non-consuming `finish`). `parse` feeds bytes 0–13 and then 18 onward.

### Encryption

A connection whose accepted handshake set `data_flags` bit 0 receives every
record encrypted with AES-128-CTR under its `DataKey`
(`derive_data_key(&conn_key)`). The counter block is stream id, epoch (LE),
sequence (LE), five zero bytes and a big-endian block index from 0
(`ctr::Ctr32BE<aes::Aes128>`); bytes 14 to 1,417 (CRC and payload) are
encrypted and flag bit 0 (`FLAG_ENCRYPTED`) is set.

- `decrypt_record(&mut [u8], &DataKey)` decrypts in place and clears flag
  bit 0, so `parse` then checks the record exactly as a plaintext one. It
  fails, leaving the bytes untouched, on a wrong length (`BadLength`), on flag
  bits 1–15 (`ReservedFlags`), and on a record without bit 0 (`NotEncrypted`):
  an encrypted connection drops plaintext records.
- `encrypt_record(&mut [u8; 1418], &DataKey)` is the C5's side, used by the
  simulator and the tests.
- On a plaintext connection `parse` rejects a record with bit 0 set
  (`ReservedFlags`), which covers the spec's "flag must match `data_flags`"
  rule for both directions.

## 4. Control protocol

### 4.1 Messages

`C2S` (client to server, sent by the PC) has three variants:

| Variant | Wire type | Body |
| --- | --- | --- |
| `Probe { device_filter }` | `PROBE` `0x23` | `DeviceId`; all zero matches any |
| `Handshake(HandshakeRequest)` | `HANDSHAKE` `0x21` | `mode`, `device_id`, `c5_nonce`, `pc_nonce`, `session_id`, `data_port`, `pc_name`, `encrypt_data` |
| `Session(SessionRequest)` | per `RequestKind` | `conn_id` and `kind` |

`RequestKind`: `Ping` (`0x22`), `Status` (`0x02`), `ConfigureCapture(Configure)`
(`0x03`), `Start` (`0x04`), `Stop` (`0x05`), `Restart` (`0x06`),
`ConfigureDevice(Configure)` (`0x07`), `DeviceInfo` (`0x08`),
`DeviceAction(DeviceAction)` (`0x09`), `UpdateBegin(UpdateBegin)` (`0x0A`) and
`UpdateStatus` (`0x0B`). `control_type()` gives the wire type and
`is_state_changing()` the spec's one-outstanding rule (configure requests,
capture changes, `DEVICE_ACTION`, `UPDATE_BEGIN`).

`S2C` (server to client, sent by the C5) has ten variants: `Discovery { device_id, nonce, active, name }`
(`0x20`), `Handshake(HandshakeResponse)` (`0x21`, with `data_flags`), `Pong { conn_id,
capture_state, epoch }` (`0x22` with `RESPONSE`), `Ack { conn_id,
request_type, result }` (`0x80`, opaque `result`), `EpochStarted { conn_id,
request_type, epoch }` (`0x82`), `Nack { conn_id, request_type, reason,
detail, reason_text }` (`0x81`), and the unsolicited `Log(LogLine)` (`0x83`),
`Event { conn_id, event }` (`0x84`) and `LogData { conn_id, chunk }` (`0x85`), a
chunk of a stored log the C5 pushes after a handshake. `RequestKind::LogRead`
(`0x0C`) reads a stored log chunk by area, generation and offset; it is not
state-changing.

### 4.1a Typed bodies

[`bodies.rs`](../crates/protocol/src/control/bodies.rs) holds the amended
bodies. Request tails and `LOG`/`EVENT` are parsed by the codec. `ACK` results
stay opaque bytes in `S2C::Ack`, because only the request tells which layout
applies; each result type has `encode` and `decode` (which requires the whole
slice to be consumed):

| Type | Used as |
| --- | --- |
| `Configure { op, entries }` | `CONFIGURE_CAPTURE` / `CONFIGURE_DEVICE` tail and their `ACK` result. `ConfigEntry::Numeric { param, target, value }` or `ConfigEntry::Text { param, value }` (target `0xFE`). Parameter numbers are in `capture_param` and `device_param`. |
| `DeviceAction` | `DEVICE_ACTION` tail. Unknown actions decode as `Other { action, args }`, so the C5 can answer `UNSUPPORTED`. |
| `SessionPage` | `LIST_SESSIONS` result: `total` and one page of `SessionEntry`. `SessionPage::of` cuts a page from the whole list. |
| `StatusResult` | `STATUS` result (62 bytes). |
| `DeviceInfo` | `DEVICE_INFO` result; `IMAGE_*` flag constants. |
| `UpdateBegin` / `UpdateTicket` | `UPDATE_BEGIN` tail / result (TCP port and token). |
| `UpdateStatus` | `UPDATE_STATUS` result and `EVENT` `UPDATE_PROGRESS`; `UpdateState` and `UpdateError` enums. |
| `LogLine`, `Event` | `LOG` and `EVENT` bodies. Unknown events decode as `Event::Other`. `Event::ConnectionEnding` keeps its reason as the raw byte; `EndingReason::from_wire` maps it, an unknown value to `Idle` as the spec asks. A `LogLine` is one part of a line: `part` holds the index and `LOG_PART_MORE`, and `text` is raw bytes, because a part may end inside a UTF-8 character; the client joins the parts before decoding. |
| `LogRead`, `LogChunk` | `LOG_READ` tail; the log chunk of its `ACK` result and of `LOG_DATA` (at most 237 data bytes). `LogArea` names the four stored logs. The chunk data is a record stream that `parse_records` splits into `LogRecord`s (`Line`, `Boot`, `Fault`, `Gap`, `Unknown`); a record cut at the end of a chunk is left for the next one. |

The small enums (`ConfigOp`, `FaultCode`, `UpdateState`, `UpdateError`,
`LogSource`, `LogLevel`, `LogArea`, `FaultTest`) have `TryFrom<u8>` and `name()`; an unknown value in a
body is `BadBody`.

### 4.2 Header flags

Flags are derived from the message, never supplied by the caller:

| Message | Flags |
| --- | --- |
| `Probe`, `Session`, `Discovery`, `Log`, `Event`, `LogData` | `0` |
| `Handshake` request | `FLAG_MODE` (`0x04`) in session mode, plus `FLAG_ENCRYPT_DATA` (`0x08`) when `encrypt_data` |
| Accepted `Handshake` response | `FLAG_RESPONSE` (`0x01`) |
| Rejected `Handshake` response, `Nack` | `FLAG_RESPONSE \| FLAG_NACK` (`0x03`) |
| `Pong`, `Ack`, `EpochStarted` | `FLAG_RESPONSE` |

The caller supplies `attempt` (must be nonzero) and `txid`.

### 4.3 `Auth` variants

| `Auth` | Valid for | Trailer |
| --- | --- | --- |
| `None` | `DISCOVERY`, `PROBE` | none |
| `Zero` | Rejected `HANDSHAKE` response | 16 zero bytes |
| `Handshake(&[u8])` | `HANDSHAKE` request; slice is the device key (key mode) or session key bytes (session mode) | `HMAC(credential, "FV2HS" ‖ header ‖ body)[:16]` |
| `Conn(&ConnKey)` | Accepted `HANDSHAKE` response, every session request, every other response, `LOG`, `EVENT` | `HMAC(conn_key, "FV2MS" ‖ header ‖ body)[:16]` |

Any other pairing fails with `AuthMismatch`.

### 4.4 Encoding

`encode_c2s(&C2S, attempt, txid, Auth)` and
`encode_s2c(&S2C, attempt, txid, Auth)` both return
`Result<Vec<u8>, ControlError>`. Checks run in this order: string lengths
(`StringTooLong`), attempt nonzero (`ZeroAttempt`), body at most 256 bytes
(`BodyTooLong`), `Auth` class (`AuthMismatch`). The encoder does not apply the
decoder's data-port and session-id rules (section 8).

### 4.5 Decoding

`decode_c2s(&[u8])` and `decode_s2c(&[u8])` return
`Result<Decoded<M>, ControlError>`. Checks run in this order:

1. At least 12 bytes, magic `0xC543`, version 2 (`TooShort`, `BadMagic`, `BadVersion`).
2. Type byte is defined (`UnknownType`).
3. Type is valid for the receiving direction (`WrongDirection`), and flags are exactly those the type allows (`BadFlags`).
4. Attempt is nonzero (`ZeroAttempt`).
5. Body length is at most 256 (`BodyTooLong`).
6. Datagram length is 12 + body, plus 16 for types with a trailer (`BadLength`).
7. Body matches the type's layout, with no trailing bytes (`BadBody`, `StringTooLong`, `InvalidUtf8`).

Direction rules ([`c2s_rules`](../crates/protocol/src/control/codec.rs),
[`s2c_rules`](../crates/protocol/src/control/codec.rs)):

| Decoder (receiver) | Allowed types and flags | Trailer | Wrong-direction types |
| --- | --- | --- | --- |
| `decode_c2s` (server, the C5) | Session requests (`0x02`–`0x0D`) and `PING`: flags `0`. `HANDSHAKE`: `FLAG_MODE`, `FLAG_ENCRYPT_DATA` and `FLAG_TAKEOVER` only. `PROBE`: flags `0` | Yes, except `PROBE` | `DISCOVERY`, `ACK`, `NACK`, `EPOCH_STARTED`, `LOG`, `EVENT`, `LOG_DATA` |
| `decode_s2c` (client, the PC) | `DISCOVERY`, `LOG`, `EVENT`, `LOG_DATA`: flags `0`. `HANDSHAKE`: `RESPONSE` or `RESPONSE\|NACK`. `PING`, `ACK`, `EPOCH_STARTED`: `RESPONSE`. `NACK`: `RESPONSE\|NACK` | Yes, except `DISCOVERY` | Session requests (`0x02`–`0x0D`), `PROBE` |

Because `PING` and `HANDSHAKE` exist in both directions, decoding one with the
wrong direction's flags gives `BadFlags`, not `WrongDirection`.

Body layouts:

- **C2S (PC to C5).** `PROBE`: 8-byte filter. `HANDSHAKE`: `device_id` (8), `c5_nonce`
  (16), `pc_nonce` (16), `session_id` (8), `data_port` (u16, nonzero), then
  `session_id` must be zero in key mode, then `pc_name` (at most 32 bytes).
  `PING`, `STATUS`, `START`, `STOP`, `RESTART`, `DEVICE_INFO`,
  `UPDATE_STATUS`: exactly `conn_id` (u32). `CONFIGURE_CAPTURE` and
  `CONFIGURE_DEVICE`: `conn_id`, `op`, `count` and exactly `count` entries.
  `DEVICE_ACTION`: `conn_id`, `action` and its arguments. `UPDATE_BEGIN`:
  `conn_id`, `image_bytes`, SHA-256, `version` (at most 32 bytes). `LOG_READ`:
  `conn_id`, `area`, `generation`, `offset`.
- **S2C (C5 to PC).** `DISCOVERY`: `device_id`, `nonce`, `active` (0 or 1), `name`
  (at most 32 bytes). `HANDSHAKE`: `accepted` (0 or 1, must equal "no NACK
  flag"), `reason`, `session_id`, `conn_id`, `data_flags` (only bit 0, and zero
  on a rejection), `reason_text` (at most 48 bytes).
  `PING`: `conn_id`, `capture_state`, `epoch`. `ACK`: `conn_id`, `request_type`,
  then all remaining bytes as opaque `result`. `EPOCH_STARTED`: `conn_id`,
  `request_type`, `epoch`. `NACK`: `conn_id`, `request_type`, `reason`,
  `detail`, `reason_text` (at most 48 bytes). `LOG`: `conn_id`, `source`,
  `level`, `dropped`, `uptime_ms`, `part`, `text` (at most 242 bytes). `EVENT`:
  `conn_id`, `event` and its data. `LOG_DATA`: `conn_id`, then the log chunk:
  `area`, `flags` (only bit 0, the end), `generation`, `offset`, `total` and at
  most 237 data bytes.

`Decoded<M> { header, message, trailer: Option<[u8; 16]> }` holds the raw
trailer, which is `None` for `DISCOVERY` and `PROBE`. `Header { control_type,
flags, attempt, txid }` holds the header fields. Neither the trailer nor the
txid is checked inside `decode_*`.

### 4.6 Verification

`verify_handshake(&[u8], credential: &[u8]) -> bool` and
`verify_message(&[u8], &ConnKey) -> bool` take the whole datagram, treat its last
16 bytes as the tag, and compare with `Mac::verify_truncated_left`, which uses
`ct_eq` (constant time) in the `digest` crate. Datagrams under 28 bytes return
`false`. Type, flags and direction are not checked.

**Call these only on a datagram that decoded successfully.** The tag's position
depends on the decoded length and trailer presence. A rejected response has a
zero trailer, which verifies under no key, so callers treat it as advisory.

### 4.6a Log summaries

`C2S` and `S2C` implement `Display` ([`control/summary.rs`](../crates/protocol/src/control/summary.rs)),
one line per message with the type name first, for logs. Examples:

```text
HANDSHAKE mode=session session=a1a2..a7a8 device=0102..0708 data_port=50123 name="lab pc" encrypt
CONFIGURE conn=0x00000001 op=SET entries=1
PONG conn=0x11223344 state=Running epoch=5
NACK req=CONFIGURE conn=0x11223344 reason=INVALID_PARAM entry=2 text="range"
LOG conn=0x11223344 source=AG32 level=info text="hi"
```

Ids are shortened with `DeviceId::short()` and `SessionId::short()` (`ShortHex`: the first
and last two bytes). Nonces, proofs and trailers are never printed, and strings that came
from the peer are quoted with escapes. `ControlType::name()` and `ReasonCode::name()` give
the short spec names (`START` for `StartCapture`, `BAD_PROOF`). Two inline tests cover the
formats.

### 4.7 `ControlError` variants

| Variant | Raised by |
| --- | --- |
| `TooShort`, `BadMagic(u16)`, `BadVersion(u8)`, `UnknownType(u8)`, `WrongDirection(ControlType)`, `BadFlags { control_type, flags }`, `BadLength { expected, actual }`, `BadBody(&'static str)`, `InvalidUtf8` | Decode |
| `ZeroAttempt`, `BodyTooLong(usize)`, `StringTooLong { max, actual }` | Encode and decode |
| `AuthMismatch` | Encode |

`UnknownValue(u8)` is the `TryFrom<u8>` error in `types.rs`. The codec maps it to
`UnknownType` or `BadBody`.

### 4.8 Usage sketches

Server (C5) side: decode a `HANDSHAKE` request, choose the credential by mode, verify.

```rust
use protocol::{C2S, DeviceId, HandshakeMode, decode_c2s, derive_session_key, verify_handshake};

fn handshake_is_authentic(datagram: &[u8], device_key: &[u8], my_id: DeviceId) -> bool {
    let Ok(decoded) = decode_c2s(datagram) else {
        return false;
    };
    let C2S::Handshake(req) = &decoded.message else {
        return false;
    };
    if req.device_id != my_id {
        return false; // spec: WRONG_DEVICE
    }
    let session_key;
    let credential: &[u8] = match req.mode {
        HandshakeMode::Key => device_key,
        // Confirm req.session_id is in the caller's store before deriving.
        HandshakeMode::Session => {
            session_key = derive_session_key(device_key, &req.device_id, &req.session_id);
            session_key.as_bytes()
        }
    };
    verify_handshake(datagram, credential)
}
```

Client (PC) side: encode a `PING` with `Auth::Conn`, then verify the reply. After an
accepted handshake, the PC derives the connection key with
`derive_conn_key(&session_key, &c5_nonce, &pc_nonce)`.

```rust
use protocol::{
    Auth, C2S, ConnKey, ControlError, RequestKind, S2C, SessionRequest, decode_s2c, encode_c2s,
    verify_message,
};

fn encode_ping(conn_id: u32, conn_key: &ConnKey, txid: u32) -> Result<Vec<u8>, ControlError> {
    let ping = C2S::Session(SessionRequest { conn_id, kind: RequestKind::Ping });
    encode_c2s(&ping, 1, txid, Auth::Conn(conn_key))
}

fn read_reply(datagram: &[u8], conn_key: &ConnKey, txid: u32) -> Option<S2C> {
    let decoded = decode_s2c(datagram).ok()?; // verify only after a successful decode
    if decoded.header.txid != txid || !verify_message(datagram, conn_key) {
        return None;
    }
    Some(decoded.message)
}
```

## 5. Keys

[`keys.rs`](../crates/protocol/src/control/keys.rs), HMAC-SHA256, byte strings
with no terminators:

| Key | Formula |
| --- | --- |
| `SessionKey` | `HMAC(device_key, "FV2SK" ‖ device_id ‖ session_id)`, 32 bytes |
| `ConnKey` | `HMAC(session_key, "FV2CK" ‖ c5_nonce ‖ pc_nonce)`, 32 bytes |
| `DataKey` | `HMAC(conn_key, "FV2DK")[:16]`, the AES-128 key of encrypted records |

`derive_session_key(&[u8], &DeviceId, &SessionId)` and
`derive_conn_key(&SessionKey, &Nonce, &Nonce)` do not validate the key length.

- **Redacted Debug.** The key types print as `SessionKey(..)`, `ConnKey(..)` or `DataKey(..)`.
  They are `Clone` only, with no `Copy` or `PartialEq`.
- **Raw bytes.** `from_bytes` and `as_bytes()` (32 bytes, 16 for `DataKey`) let the caller load and
  save keys. The crate does no persistence.
- **Device key length.** `validate_device_key` accepts 16 to 63 bytes inclusive
  (`DEVICE_KEY_LEN`): the key doubles as the WPA2 passphrase of the C5 setup
  access point, which allows at most 63. Nothing calls it internally.
- **What the PC persists.** Per the spec, `device_id`, `session_id` and
  `session_key` for each paired C5, never the device key. Not enforced here.
- **The `expect` calls.** There are three, none reachable from untrusted input,
  and no `unwrap`, `panic!` or `unsafe` in `src/`:
  - `new_mac` in [`keys.rs`](../crates/protocol/src/control/keys.rs): HMAC
    accepts keys of any length. It needs the `hmac::KeyInit` trait in scope.
  - `infallible` in [`wire.rs`](../crates/protocol/src/control/wire.rs): the
    one place that unwraps writes to a `Vec<u8>`, which cannot fail.
  - `encode_record` in [`data.rs`](../crates/protocol/src/data.rs): writes into
    a buffer of exactly `RECORD_BYTES`.

## 6. Replay window

[`replay.rs`](../crates/protocol/src/control/replay.rs) holds `highest` (the
largest accepted txid) and `seen`, a 64-bit map in which bit `i` means txid
`highest - i` was seen. A new window has both set to 0.

`check(txid) -> ReplayVerdict`:

| Condition | Verdict | State change |
| --- | --- | --- |
| `txid == 0` | `Drop` | None |
| `txid > highest` | `New` | Shift `seen` by the gap (cleared at 64 or more), set bit 0, `highest = txid` |
| `highest - txid >= 64` | `Drop` | None |
| Bit already set | `Duplicate` | None |
| Otherwise | `New` | Set the bit |

Txids are compared as plain `u32` values with no wraparound handling. The spec
matches this: a connection must re-handshake before its txid would wrap.

**Call only after the trailer has verified.** A `New` verdict mutates the
window. On `Duplicate`, the caller replays a cached response if it has one, and
otherwise drops the datagram. The crate has no response cache.

## 7. Sequencer

[`sequencer.rs`](../crates/protocol/src/sequencer.rs) reorders the data records
of each of the three streams for the accepted epoch and reports sequences that
never arrived. Time is injected as milliseconds from any monotonic origin.

**Policy.** The sequencer only reports losses. Discarding the affected frame and
deciding whether to restart the capture belong to the `codec` crate's decoder and
`LossMonitor` (M3). A single missing, duplicated or reordered record never needs
a restart.

### API

| Item | Role |
| --- | --- |
| `Sequencer::new(SequencerConfig)` | No epoch started, so every record is `OtherEpoch` |
| `start_epoch(epoch)` | Accepts `epoch`, clears every stream's held records, and sets each next expected sequence to 0 |
| `stop()` | Accepts no epoch and clears held records; every record is `OtherEpoch` until `start_epoch` |
| `epoch()` | The accepted epoch, if any |
| `push(&DataRecord, now_ms, &mut Vec<SequencerEvent>) -> PushOutcome` | Offers one validated record; releases in-order data, and anything it unblocks, into `events` |
| `poll(now_ms, &mut Vec<SequencerEvent>)` | Declares gaps lost whose oldest held record has waited `max_wait_ms`; call it periodically |
| `stats(stream) -> SequencerStats` | Counters; all zero for a stream id outside 0 to 2 |

`SequencerConfig { max_held: 8, max_wait_ms: 20 }` is the default.

### Semantics

For expected sequence `e` and received `s`, `d = s.wrapping_sub(e)`:

| `d` | Result |
| --- | --- |
| `0` | `Accepted`. Emit `Chunk`, advance, then release the consecutive held records. |
| `1` to `2^31 - 1` (ahead) | Hold a copy of the payload. `Duplicate` if that sequence is already held, else `Accepted`. |
| `2^31` or more (behind) | `Stale`. Held records are always ahead, so a behind record is never a duplicate of a held one. |

Checks run in this order: stream id outside 0 to 2 (`OtherEpoch`, uncounted; a
parsed record cannot have one), epoch (`OtherEpoch`), then distance.

**Declaring a loss.** The gap before the lowest held sequence is lost: emit
`Lost { stream, first: expected, count }`, jump `expected` to that sequence, then
release the consecutive held records. This happens:

- in `push`, while more than `max_held` records are held (repeating while the
  limit is still exceeded), so a stream never holds more than `max_held` records
  after a call, and never more than `max_held + 1` at any moment;
- in `poll`, while the oldest held record of a stream (by arrival time) has
  waited at least `max_wait_ms`. A jump of any size is one gap, and `count` is
  its real length.

### Events and stats

`SequencerEvent::Chunk { stream, sequence, payload }` is the next in-order chunk.
`SequencerEvent::Lost { stream, first, count }` is emitted before the chunk that
follows the gap, so consumers see the loss at the right position in the stream.

`SequencerStats` has `released`, `lost` (sequences, not gaps), `duplicates`,
`stale`, `reordered` (held chunks released because their gap filled; chunks
released after a loss are not counted) and `other_epoch` (counted on the
record's own stream). **Counters persist across epochs**, including through
`start_epoch` and `stop`, so they are session totals.

## 8. Implementation choices beyond the spec

Each item is enforced in the decoder ([`codec.rs`](../crates/protocol/src/control/codec.rs)) unless marked otherwise.

- A `HANDSHAKE` response whose `accepted` disagrees with the NACK flag is
  rejected (`decode_s2c`).
- `HANDSHAKE` with `data_port == 0` is rejected, as is a key-mode `HANDSHAKE`
  with a nonzero `session_id` (`decode_c2s`).
- `DISCOVERY` `active` other than 0 or 1 is rejected (`BodyReader::flag`).
- Unknown reason, capture-state, request-type, configure-op, log-level,
  update-state and update-error values are rejected as `BadBody`. Unknown
  `DEVICE_ACTION` and `EVENT` numbers are kept (`Other`): the first so the C5 can
  answer `UNSUPPORTED`, the second so a newer C5's events still reach the log.
- Bodies without a tail must be exactly `conn_id`. `ACK` keeps every byte after
  `request_type` opaque; the result types in `bodies.rs` decode it.
- A numeric configure entry may not use the string target `0xFE` (encoder).
- A type valid only in the other direction gives `WrongDirection` (`c2s_rules`
  and `s2c_rules`). The encoder needs no such check, because `C2S` and `S2C`
  contain only their own types.
- The encoder checks only string lengths, body size, attempt and `Auth`, not
  `data_port` or `session_id` (section 4.4). The `expect` calls are described in section 5.

## 9. Tests

Counts are `#[test]` attributes per file. Run from the repository root (the crate
is a workspace member).

| File | Count | Covers |
| --- | ---: | --- |
| [`data_record.rs`](../crates/protocol/tests/data_record.rs) | 10 | CRC check value; golden header and CRC; parse round trip; each `DataError` variant (CRC refreshed); payload bit flip gives `BadCrc` |
| [`control_vectors.rs`](../crates/protocol/tests/control_vectors.rs) | 18 | Derived keys (with the data key) and inputs; vector list; encode, decode, re-encode of all 22 vectors; flags and types; wrong credentials; every one-byte tamper of a `PING`; framing, direction, body and string errors; encoder `AuthMismatch` and limits; key length and redacted Debug; enum conversions; the encrypted record vector and decryption back to plaintext; decryption refusals; result-body round trips; request tails without vectors |
| [`replay_sequencer.rs`](../crates/protocol/tests/replay_sequencer.rs) | 18 | Replay verdict sequence; in-order release; no epoch; other epoch; duplicate; stale; reorder; loss by held limit and by poll; younger gaps kept; multiple gaps; large jump; half-range distance; independent streams; `start_epoch`; `stop`; unknown-stream stats; bounded holding |
| [`sequencer.rs`](../crates/protocol/src/sequencer.rs) (inline) | 2 | Wraparound modulo 2^32 (hold and release; loss across the wrap) |
| [`control/summary.rs`](../crates/protocol/src/control/summary.rs) (inline) | 2 | `Display` summaries of every `C2S` and `S2C` variant |
| **Total** | **50** | |

`data_record.rs` loads `spec/v2/golden_vectors.json`, and `control_vectors.rs`
loads `spec/v2/control_golden_vectors.json` (and the record vector for the
encryption test), both through `CARGO_MANIFEST_DIR`.
Each control vector is encoded and compared byte for byte. The bytes are then
decoded, re-encoded from the decoded message and header, compared again, and
their trailer is verified under the expected credential.

```
cargo test -p protocol
cargo clippy -p protocol --all-targets -- -D warnings
cargo fmt --all -- --check
```

## 10. Open items

- **No parameter validation.** Configure entries are carried as numbers; ranges,
  targets and the *stopped* rule are the C5's (and the simulator's) business.
- This crate implements both directions, so the PC app and the simulator share
  it.

Gaps where the crate is looser than the spec:

- A rejected `HANDSHAKE` response's trailer is not required to be zero, and its
  `session_id` and `conn_id` are not required to be zero.
- An accepted `HANDSHAKE` response's `reason` is not required to be `OK`.
- `DISCOVERY` attempt is not required to be 1.
- The encoder accepts `data_port == 0` and a nonzero `session_id` in key mode,
  which the decoder rejects, so the encoder can produce datagrams this crate refuses.
- `ACK`'s `request_type` accepts any defined `ControlType`, not only request types.
- `encode_record` does not check `stream_id < 3`, which the spec requires.
- `ACK` result types are decoded only on request; the codec does not know
  which layout an `ACK` carries.
