# `protocol` crate: code review notes

A reviewer's guide to [`crates/protocol`](../crates/protocol), checked against
the vendored specs [`DATA_RECORD.md`](../spec/v2/DATA_RECORD.md) and
[`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md) (provenance in
[`PROVENANCE.md`](../spec/PROVENANCE.md)).

## Terminology

The **client** is the PC application and the **server** is the ESP32-C5.
`C2S` means client-to-server (PC to C5) and `S2C` means server-to-client
(C5 to PC). Type and function names use these terms (`C2S`, `S2C`,
`encode_c2s`, `decode_s2c`). Field names defined by the spec keep the device
names: `c5_nonce`, `pc_nonce` and `pc_name`.

## 1. Purpose and scope

The crate implements the AG32 data record v2 (parse and encode) and the
PC-to-C5 UDP control protocol v2 (encode, decode, trailer verification, key
derivation, replay window), plus per-stream reorder and loss tracking for records (the sequencer).

- **Pure.** No I/O, no async. Callers own sockets, timers, retransmission and
  persistence ([`lib.rs`](../crates/protocol/src/lib.rs)).
- **Dependencies.** `byteorder` 1.5, `hmac` 0.13, `sha2` 0.11 and `thiserror` 2.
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
| [`data.rs`](../crates/protocol/src/data.rs) | Record layout, parse, encode | `DataRecord`, `DataError`, `encode_record`, constants |
| [`sequencer.rs`](../crates/protocol/src/sequencer.rs) | Per-stream reorder and loss tracking | `Sequencer`, `SequencerConfig`, `SequencerEvent`, `SequencerStats`, `PushOutcome` |
| [`control/types.rs`](../crates/protocol/src/control/types.rs) | Constants, enums, identifiers | `ControlType`, `ReasonCode`, `CaptureState`, `HandshakeMode`, `DeviceId`, `SessionId`, `Nonce`, `UnknownValue`, `FLAG_*` |
| [`control/summary.rs`](../crates/protocol/src/control/summary.rs) | One-line `Display` of `C2S` and `S2C` for logs | `impl Display`, 2 inline tests |
| [`control/codec.rs`](../crates/protocol/src/control/codec.rs) | Messages, encode, decode, verify | `C2S`, `S2C`, `Header`, `Decoded`, `Auth`, `ControlError`, `encode_*`, `decode_*`, `verify_*` |
| [`control/keys.rs`](../crates/protocol/src/control/keys.rs) | Key length check, HMAC derivations | `SessionKey`, `ConnKey`, `KeyError`, `validate_device_key`, `derive_*_key` |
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
5. Reserved flags (bytes 6–7) are zero: `ReservedFlags(u16)`.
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

## 4. Control protocol

### 4.1 Messages

`C2S` (client to server, sent by the PC) has three variants:

| Variant | Wire type | Body |
| --- | --- | --- |
| `Probe { device_filter }` | `PROBE` `0x23` | `DeviceId`; all zero matches any |
| `Handshake(HandshakeRequest)` | `HANDSHAKE` `0x21` | `mode`, `device_id`, `c5_nonce`, `pc_nonce`, `session_id`, `data_port`, `pc_name` |
| `Session(SessionRequest)` | per `RequestKind` | `conn_id` and `kind` |

`RequestKind`: `Ping` (`0x22`), `Status` (`0x02`), `Configure(Vec<u8>)` (`0x03`,
opaque body), `Start` (`0x04`), `Stop` (`0x05`), `Restart` (`0x06`).

`S2C` (server to client, sent by the C5) has six variants: `Discovery { device_id, nonce, active, name }`
(`0x20`), `Handshake(HandshakeResponse)` (`0x21`), `Pong { conn_id,
capture_state, epoch }` (`0x22` with `RESPONSE`), `Ack { conn_id,
request_type, result }` (`0x80`, opaque `result`), `EpochStarted { conn_id,
request_type, epoch }` (`0x82`), and `Nack { conn_id, request_type, reason,
reason_text }` (`0x81`).

### 4.2 Header flags

Flags are derived from the message, never supplied by the caller:

| Message | Flags |
| --- | --- |
| `Probe`, `Session`, `Discovery` | `0` |
| `Handshake` request | `FLAG_MODE` (`0x04`) in session mode, else `0` |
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
| `Conn(&ConnKey)` | Accepted `HANDSHAKE` response, every session request, every other response | `HMAC(conn_key, "FV2MS" ‖ header ‖ body)[:16]` |

Any other pairing fails with `AuthMismatch`.

### 4.4 Encoding

`encode_c2s(&C2S, attempt, txid, Auth)` and
`encode_s2c(&S2C, attempt, txid, Auth)` both return
`Result<Vec<u8>, ControlError>`. Checks run in this order: string lengths
(`StringTooLong`), attempt nonzero (`ZeroAttempt`), body at most 96 bytes
(`BodyTooLong`), `Auth` class (`AuthMismatch`). The encoder does not apply the
decoder's data-port and session-id rules (section 8).

### 4.5 Decoding

`decode_c2s(&[u8])` and `decode_s2c(&[u8])` return
`Result<Decoded<M>, ControlError>`. Checks run in this order:

1. At least 12 bytes, magic `0xC543`, version 2 (`TooShort`, `BadMagic`, `BadVersion`).
2. Type byte is defined (`UnknownType`).
3. Type is valid for the receiving direction (`WrongDirection`), and flags are exactly those the type allows (`BadFlags`).
4. Attempt is nonzero (`ZeroAttempt`).
5. Body length is at most 96 (`BodyTooLong`).
6. Datagram length is 12 + body, plus 16 for types with a trailer (`BadLength`).
7. Body matches the type's layout, with no trailing bytes (`BadBody`, `StringTooLong`, `InvalidUtf8`).

Direction rules ([`c2s_rules`](../crates/protocol/src/control/codec.rs),
[`s2c_rules`](../crates/protocol/src/control/codec.rs)):

| Decoder (receiver) | Allowed types and flags | Trailer | Wrong-direction types |
| --- | --- | --- | --- |
| `decode_c2s` (server, the C5) | `STATUS`, `CONFIGURE`, `START`, `STOP`, `RESTART`, `PING`: flags `0`. `HANDSHAKE`: `FLAG_MODE` only. `PROBE`: flags `0` | Yes, except `PROBE` | `DISCOVERY`, `ACK`, `NACK`, `EPOCH_STARTED` |
| `decode_s2c` (client, the PC) | `DISCOVERY`: flags `0`. `HANDSHAKE`: `RESPONSE` or `RESPONSE\|NACK`. `PING`, `ACK`, `EPOCH_STARTED`: `RESPONSE`. `NACK`: `RESPONSE\|NACK` | Yes, except `DISCOVERY` | `STATUS`, `CONFIGURE`, `START`, `STOP`, `RESTART`, `PROBE` |

Because `PING` and `HANDSHAKE` exist in both directions, decoding one with the
wrong direction's flags gives `BadFlags`, not `WrongDirection`.

Body layouts:

- **C2S (PC to C5).** `PROBE`: 8-byte filter. `HANDSHAKE`: `device_id` (8), `c5_nonce`
  (16), `pc_nonce` (16), `session_id` (8), `data_port` (u16, nonzero), then
  `session_id` must be zero in key mode, then `pc_name` (at most 32 bytes).
  `PING`, `STATUS`, `START`, `STOP`, `RESTART`: exactly `conn_id` (u32).
  `CONFIGURE`: `conn_id`, then all remaining bytes as opaque data.
- **S2C (C5 to PC).** `DISCOVERY`: `device_id`, `nonce`, `active` (0 or 1), `name`
  (at most 32 bytes). `HANDSHAKE`: `accepted` (0 or 1, must equal "no NACK
  flag"), `reason`, `session_id`, `conn_id`, `reason_text` (at most 48 bytes).
  `PING`: `conn_id`, `capture_state`, `epoch`. `ACK`: `conn_id`, `request_type`,
  then all remaining bytes as opaque `result`. `EPOCH_STARTED`: `conn_id`,
  `request_type`, `epoch`. `NACK`: `conn_id`, `request_type`, `reason`,
  `reason_text` (at most 48 bytes).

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
HANDSHAKE mode=session session=a1a2..a7a8 device=0102..0708 data_port=50123 name="lab pc"
PONG conn=0x11223344 state=Running epoch=5
NACK req=START conn=0x11223344 reason=BUSY text="busy"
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

`derive_session_key(&[u8], &DeviceId, &SessionId)` and
`derive_conn_key(&SessionKey, &Nonce, &Nonce)` do not validate the key length.

- **Redacted Debug.** Both key types print as `SessionKey(..)` or `ConnKey(..)`.
  They are `Clone` only, with no `Copy` or `PartialEq`.
- **Raw bytes.** `from_bytes([u8; 32])` and `as_bytes()` let the caller load and
  save keys. The crate does no persistence.
- **Device key length.** `validate_device_key` accepts 16 to 64 bytes inclusive
  (`DEVICE_KEY_LEN`), the spec's 128-bit minimum. Nothing calls it internally.
- **What the PC persists.** Per the spec, `device_id`, `session_id` and
  `session_key` for each paired C5, never the device key. Not enforced here.
- **The `expect` calls.** There are three, none reachable from untrusted input,
  and no `unwrap`, `panic!` or `unsafe` in `src/`:
  - `new_mac` in [`keys.rs`](../crates/protocol/src/control/keys.rs): HMAC
    accepts keys of any length. It needs the `hmac::KeyInit` trait in scope.
  - `infallible` in [`codec.rs`](../crates/protocol/src/control/codec.rs): the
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
- Unknown reason, capture-state and request-type values are rejected as
  `BadBody` (`request_type`, `reason` and `decode_s2c`).
- `PING` and `STATUS` bodies must be exactly `conn_id`. `CONFIGURE_CAPTURE` and
  `ACK` keep every byte after `conn_id` opaque.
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
| [`control_vectors.rs`](../crates/protocol/tests/control_vectors.rs) | 14 | Derived keys and inputs; vector list; encode, decode, re-encode of all 18 vectors; flags and types; wrong credentials; every one-byte tamper of a `PING`; framing, direction, body and string errors; encoder `AuthMismatch` and limits; key length and redacted Debug; enum conversions |
| [`replay_sequencer.rs`](../crates/protocol/tests/replay_sequencer.rs) | 18 | Replay verdict sequence; in-order release; no epoch; other epoch; duplicate; stale; reorder; loss by held limit and by poll; younger gaps kept; multiple gaps; large jump; half-range distance; independent streams; `start_epoch`; `stop`; unknown-stream stats; bounded holding |
| [`sequencer.rs`](../crates/protocol/src/sequencer.rs) (inline) | 2 | Wraparound modulo 2^32 (hold and release; loss across the wrap) |
| [`control/summary.rs`](../crates/protocol/src/control/summary.rs) (inline) | 2 | `Display` summaries of every `C2S` and `S2C` variant |
| **Total** | **46** | |

`data_record.rs` loads `spec/v2/golden_vectors.json`, and `control_vectors.rs`
loads `spec/v2/control_golden_vectors.json`, both through `CARGO_MANIFEST_DIR`.
Each control vector is encoded and compared byte for byte. The bytes are then
decoded, re-encoded from the decoded message and header, compared again, and
their trailer is verified under the expected credential.

```
cargo test -p protocol
cargo clippy -p protocol --all-targets -- -D warnings
cargo fmt --all -- --check
```

## 10. Open items

- **`STATUS` result layout is unspecified.** The `ACK` result stays opaque bytes.
- **`CONFIGURE_CAPTURE` body is unspecified.** The C5 answers `NACK UNSUPPORTED`
  until it is. The crate carries the body as `Configure(Vec<u8>)`.
- **C5 firmware is not migrated.** The spec says it still implements control v1.
  This crate implements both directions, so the PC app and the
  simulator (M4) share it.

Gaps where the crate is looser than the spec:

- A rejected `HANDSHAKE` response's trailer is not required to be zero, and its
  `session_id` and `conn_id` are not required to be zero.
- An accepted `HANDSHAKE` response's `reason` is not required to be `OK`.
- `DISCOVERY` attempt is not required to be 1.
- The encoder accepts `data_port == 0` and a nonzero `session_id` in key mode,
  which the decoder rejects, so the encoder can produce datagrams this crate refuses.
- `ACK`'s `request_type` accepts any defined `ControlType`, not only request types.
- `encode_record` does not check `stream_id < 3`, which the spec requires.
- The spec leaves PC-side session revocation unspecified, and the crate has no support for it.
