# `sim` crate: code review notes

A reviewer's guide to [`crates/sim`](../crates/sim), checked against the source
and the tests. The server side of the protocol is specified in
[`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md). The codec and protocol behaviour
the simulator relies on is covered in [`codec-crate.md`](codec-crate.md) and
[`protocol-crate.md`](protocol-crate.md). Terms follow the
[terminology note](protocol-crate.md#terminology): the **client** is the PC
application, the **server** is the ESP32-C5, and `C2S` and `S2C` name the two
directions.

## 1. Purpose and scope

The simulator stands in for the C5 so that the PC application can be tested
before hardware exists. It provides:

- **The control server.** The server side of control v2: `DISCOVERY`
  broadcasts, `PROBE` answers, key and session handshakes, authenticated session
  requests, liveness and takeover.
- **A data source.** Three synthetic cameras, encoded with the reference encoder
  from `codec` and sent as `DATA_RECORD` datagrams. Faults can be injected on the
  control and the data path.

It does not model:

- the C5-to-AG32 link or the AG32. `command_delay_ms` stands in for the AG32
  latency, and every command succeeds. The simulator never sends `FAILED` or
  `TIMEOUT`;
- real cameras, the FPGA or the DVP interface. Frames are computed in software;
- Wi-Fi, lwIP or the C5 firmware, so there is no real timing or buffering;
- key storage. The device key stays in memory for the run. Only session ids are
  written to disk.

The implementation uses two `std::thread` workers and blocking `UdpSocket`s.
The control thread polls a non-blocking socket (every 1 ms), which also serves as the timer tick. There is no async runtime. Secrets
come from `rand::rng()`, and only the fault injection is seeded.

## 2. Module map

| File | Responsibility | Main items |
| --- | --- | --- |
| [`lib.rs`](../crates/sim/src/lib.rs) | Crate root: starts the threads and the handle | `Simulator::spawn`, `SimHandle` |
| [`config.rs`](../crates/sim/src/config.rs) | Configuration, fault settings, errors, key and id helpers | `SimConfig`, `FaultConfig`, `SimError`, `generate_key`, `parse_device_id`, `DEFAULT_TEST_KEY` |
| [`control.rs`](../crates/sim/src/control.rs) | Control thread: discovery, probe, handshake, session requests, timers | `Server`, `Conn`, `next_epoch` |
| [`data.rs`](../crates/sim/src/data.rs) | Data thread: scheduling, encoding, pacing, record send, data faults | `run`, `Run` |
| [`shared.rs`](../crates/sim/src/shared.rs) | State shared by the threads and the handle | `SimStats`, `Shared`, `DataCtl` |
| [`store.rs`](../crates/sim/src/store.rs) | Session id file, LRU order, hex helpers | `SessionStore`, `SESSION_CAPACITY` |
| [`synth.rs`](../crates/sim/src/synth.rs) | Deterministic synthetic camera content | `synthetic_frame` |
| [`main.rs`](../crates/sim/src/main.rs) | Command-line binary | `Args`, `build_config` |

## 3. Running it

Run from the repository root with `cargo run -p sim -- <flags>`.

| Flag | Default | Meaning |
| --- | --- | --- |
| `--key KEY` | none | Device key, 16 to 64 bytes. Required unless `--generate-key` is given. |
| `--generate-key` | off | Generates a key, prints it and uses it. Conflicts with `--key`. |
| `--device-id HEX16` | `53494dc500000001` | Device id as 16 hex digits. |
| `--name NAME` | `facial-sim` | Name announced in `DISCOVERY`. |
| `--control-port PORT` | 47531 | Control UDP port, bound on all interfaces. |
| `--discovery-target IP:PORT` | `255.255.255.255:47530` | Where `DISCOVERY` is sent while idle. |
| `--session-store PATH` | none | JSON session store. Without it, sessions are kept in memory. |
| `--fps F` | 30 | Frames per second per camera. |
| `--command-delay-ms MS` | 30 | Simulated AG32 latency of START, STOP and RESTART. |
| `--idle-timeout-ms MS` | 5000 | Connection end after this long without a verified session packet. |
| `--drop-rate P` | 0 | Probability that a data record is not sent. |
| `--duplicate-rate P` | 0 | Probability that a data record is sent twice. |
| `--reorder-rate P` | 0 | Probability that a data record swaps with the next one of its stream. |
| `--crc-corrupt-rate P` | 0 | Probability that a data record is sent with a stale CRC. |
| `--bit-flip-rate P` | 0 | Probability that a payload bit is flipped with the CRC repaired. |
| `--drop-control-reply-rate P` | 0 | Probability that a handshake or session response is not sent. |
| `--silent` | off | Ignores every control packet. |
| `--seed N` | 1 | Seed of the fault RNG. |

The discovery interval (1000 ms) is not a flag. It can be set only in the library.

```text
# Fresh key, 30 fps, no faults. Copy the printed key into the PC app.
cargo run -p sim -- --generate-key --fps 30

# Fault injection, persistent sessions and a fixed seed (<KEY> from an earlier run).
cargo run -p sim -- --key <KEY> --session-store sessions.json --drop-rate 0.01 --seed 7

# Loopback: the PC app on the same machine listens for DISCOVERY on port 47530.
cargo run -p sim -- --key <KEY> --discovery-target 127.0.0.1:47530
```

A new key on every run changes `session_key`, so sessions the PC stored for an
earlier key fail with `BAD_PROOF` or `UNKNOWN_SESSION`. Keep the key between runs
when testing resumption.

Output: `--generate-key` prints `generated key: <key>` on stdout. Everything
else goes to stderr. It starts with `sim: control socket on <addr>`, then
prefixed event lines such as `connected: ...`, `capture started, epoch N`,
`capture stopped` and `connection ended: <reason>`. Every 2 seconds a stats line
follows, for example `sim: connected=true state=Running epoch=2 sent=[...] dropped_ctl=0`.
A startup error prints `sim: <error>` and exits with failure.

## 4. Library API

Public items are re-exported from [`lib.rs`](../crates/sim/src/lib.rs).

### 4.1 `SimConfig`

| Field | Default | Meaning |
| --- | --- | --- |
| `key` | `DEFAULT_TEST_KEY` | Device key, 16 to 64 bytes. |
| `device_id` | `DEFAULT_DEVICE_ID` | Announced in `DISCOVERY`. |
| `name` | `"facial-sim"` | Announced name, at most 32 bytes. |
| `control_bind` | `0.0.0.0:47531` | Control socket address. Port 0 picks a free port. |
| `discovery_target` | `255.255.255.255:47530` | Destination of `DISCOVERY` while idle. |
| `discovery_interval_ms` | 1000 | Time between idle `DISCOVERY` sends. Must be nonzero. |
| `session_store` | `None` | Path of the session store. `None` keeps sessions in memory. |
| `fps` | 30.0 | Frames per second per camera. Finite, above 0 and at most 1000. |
| `command_delay_ms` | 30 | Simulated AG32 latency of START, STOP and RESTART. |
| `idle_timeout_ms` | 5000 | Connection end after this long without a verified session packet. Must be nonzero. |
| `faults` | all zero or `false` | Initial fault settings. |
| `seed` | 1 | Seed of the fault RNG. Secrets never use it. |
| `log` | `None` | Optional `LogSink` for event lines. |

`DEFAULT_TEST_KEY` is `SIMTESTKEYABCDEFGHJKMNPQRS`. It is published in the source,
so it is for tests only and must never be used on a real device. Use
`generate_key()` instead. `DEFAULT_DEVICE_ID` is the ASCII bytes `SIM` followed by
`C5 00 00 01`. `validate` checks the key (through `protocol::validate_device_key`),
the name length (`MAX_NAME_BYTES`, 32), `fps` and the two nonzero intervals.

### 4.2 `FaultConfig`

| Field | Default | Applies to | Effect |
| --- | --- | --- | --- |
| `drop_rate` | 0 | data | Record not sent. |
| `duplicate_rate` | 0 | data | Record sent twice. |
| `reorder_rate` | 0 | data | Record held, then sent after the next sent record of its stream. |
| `crc_corrupt_rate` | 0 | data | Payload bit flipped after encoding. The CRC is stale. |
| `bit_flip_rate` | 0 | data | Payload bit flipped before encoding. The CRC is recomputed (section 8.1). |
| `drop_control_reply_rate` | 0 | control | Handshake and session response not sent, but still cached. |
| `silent` | `false` | control | Every control datagram is ignored, `PROBE` included. |

Rates are clamped to `0.0..=1.0`, and NaN becomes 0.

### 4.3 `Simulator` and `SimHandle`

| Item | Behaviour |
| --- | --- |
| `Simulator::spawn(SimConfig)` | Validates, opens the store, binds the control socket (broadcast enabled, non-blocking; any failure is a `SimError::Socket`), starts `sim-control` and `sim-data`. Returns `Result<SimHandle, SimError>`. |
| `control_addr()` | Bound address, with port 0 resolved. |
| `set_faults(FaultConfig)` | Replaces the faults (sanitized). Applies to the next packet or record. |
| `stats()` | Clones the current `SimStats`. |
| `shutdown(self)` | Same as dropping the handle. |
| `Drop` | Sets the shutdown flag and joins both threads. A panicked thread is ignored. |

### 4.4 `SimStats`

| Group | Fields |
| --- | --- |
| Data | `records_sent: [u64; 3]` (duplicates included, drops excluded), `frames_encoded: [u64; 3]`, `records_dropped` (also counts a record held for reordering that was lost when its run ended), `records_duplicated`, `records_reordered`, `records_crc_corrupted`, `records_bit_flipped`, `data_send_errors` |
| Control | `control_dropped`, `replies_dropped`, `requests_handled`, `discoveries_sent`, `probes_answered`, `handshakes_accepted`, `handshakes_rejected`, `connections_ended`, `store_write_errors`, `data_bind_errors` |
| State | `epoch: u16` (0 until the first START), `capture_state`, `connected` |

### 4.5 Helpers and errors

| Item | Notes |
| --- | --- |
| `synthetic_frame(stream: u8, frame_index: u64)` | Pure function. Streams above 2 use the stream 2 pattern. Returns a boxed 224 x 224 array. |
| `generate_key() -> String` | 26 base32 characters (130 bits) from `rand::rng()`. |
| `parse_device_id(&str)` | Exactly 16 hex digits. |
| `SessionStore` | `open(Option<PathBuf>)`, `contains`, `issue`, `touch`, `len`, `is_empty`. `SESSION_CAPACITY` is 8. |
| `SimError` | `Key`, `Config`, `Socket`, `Store { path, reason }`, `Thread`. |
| `LogSink` | Wraps `Arc<dyn Fn(&str) + Send + Sync>`. |

## 5. Threads and data flow

| Thread | Owns | Reads | Writes |
| --- | --- | --- | --- |
| `sim-control` (`Server::run`) | Control socket, `SessionStore`, issued nonces, handshake and session caches, the active `Conn`, control RNG | `Shared.faults`, `Shared.shutdown` | `SimStats`; `DataCtl` through `set_run`; the log sink |
| `sim-data` (`data::run`) | The current `Run`: its own UDP socket, encoders, queues, held record, fault RNG | `DataCtl`, `Shared.faults`, `Shared.shutdown` | `SimStats` data counters |
| Caller (`SimHandle`) | Nothing | `SimStats` (cloned) | `Shared.faults`; `Shared.shutdown` on drop |

[`shared.rs`](../crates/sim/src/shared.rs) holds the state in one `Arc<Shared>`:
a `Mutex<SimStats>`, a `Mutex<FaultConfig>`, a `Mutex<DataCtl>`, an `AtomicBool`
for shutdown and the optional log sink. Locks are held for one update or copy.
Poisoned locks are read through `into_inner`.

The control thread drives the data thread through `DataCtl`. Each `set_run` bumps
`generation` and stores `Some((epoch, data_addr))` or `None`. The data loop
compares the generation about every 1 ms while capture runs (2 ms while stopped),
and on a change it drops its `Run` and builds a new one. A START goes like this:

1. `begin_change` sets `Starting` and calls `set_run(None)`, so data stops.
2. `finish_pending`, once the command delay has passed, advances the epoch and
   calls `set_run(Some((epoch, data_addr)))`.
3. The data thread builds a fresh `Run`: a new UDP socket, new encoders, frame 0.

On drop, the control loop exits within one 1 ms poll and the data loop
within 1 to 2 ms. If the data thread fails to spawn, `spawn` sets the flag and
returns an error. It does not join the control thread, which exits on its own.

## 6. Control behaviour against the spec

Section numbers refer to [`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md). Packet
decoding and the trailer checks are the protocol crate's, so see
[section 4 of the protocol notes](protocol-crate.md#4-control-protocol).

### 6.1 Discovery and probe

- While no connection is active, `tick` broadcasts `DISCOVERY` every
  `discovery_interval_ms`. Each one carries a fresh 16-byte nonce.
- A matching `PROBE` (filter all zero, or equal to the device id) gets a unicast
  `DISCOVERY` to its source, whether or not a connection exists. Replies are
  limited to one per 100 ms per source `ip:port`. The table holds 64 sources,
  is cleared when full, and expires entries after 1 s.

### 6.2 Nonce tracking

The server keeps the last three issued `c5_nonce` values (`NONCE_SLOTS`), each
valid for 10 s (`NONCE_LIFETIME`). A successful handshake consumes its nonce.
Every `DISCOVERY`, broadcast or probe reply, takes a slot. At the default 1 Hz
broadcast the slots turn over in about 3 seconds, so a PC that handshakes more
than about 3 seconds after discovery gets `STALE_NONCE`. This follows the spec's
"last three ... within 10 s" wording, so it is a fact for the PC developers,
not a simulator bug.

### 6.3 Handshake checks and reason codes

`on_handshake` first looks for a cached response with the same `pc_nonce` and
resends it. Otherwise the checks run in this order, and the first failure is the
reply:

| Order | Check | Reply | Notes |
| --- | --- | --- | --- |
| 1 | `device_id` equals the device id | `WRONG_DEVICE` (4) | Runs before the nonce and proof checks. |
| 2 | `c5_nonce` is an unexpired issued slot | `STALE_NONCE` (3) | Not consumed here. |
| 3 | Session mode: `session_id` is in the store | `UNKNOWN_SESSION` (2) | |
| 4 | Trailer verifies with the device key (key mode) or `session_key` (session mode) | `BAD_PROOF` (1) | |

A rejection carries flags `RESPONSE | NACK`, a zero trailer, a zero `session_id`
and `conn_id` 0. Its text is `wrong device`, `stale nonce`, `unknown session` or
`bad proof`. It is logged, and it is cached by `pc_nonce` like an acceptance.

An accepted handshake takes these steps, in order: end any active connection
(`takeover`), consume the `c5_nonce`, issue a session id (key mode) or `touch`
the given one (session mode), derive `session_key` and `conn_key`, draw a random
nonzero `conn_id`, record the endpoint and data port, set the state to
`Stopped`, and send `OK` with the trailer keyed by `conn_key`.

### 6.4 Session store

The file is pretty-printed JSON with one key, `sessions`. Each entry is 16
lowercase hex digits, least recently used first:

```json
{ "sessions": ["0f2a9c41d7e35b08", "a61c04be92d07f3e"] }
```

- **Capacity.** 8. The spec requires at least four. A ninth issue drops the
  front entry. `touch` moves an id to the back.
- **Missing file** is an empty store, and the file is created on the first save.
- **Corrupt file.** Invalid JSON, a malformed id, or a read error other than
  "not found" makes `open` fail with `SimError::Store`. The file is left
  untouched, so a damaged store is never overwritten.
- **Over-capacity file.** The newest 8 ids are kept in memory. The file is
  rewritten on the next save.
- **Writes** go to `<path>.tmp`, then rename over the target.

The device key is never stored. `session_key` is derived when needed.

### 6.5 Connection keys, replay and response caches

`conn_key = derive_conn_key(session_key, c5_nonce, pc_nonce)`, derived once per
connection. Session requests follow spec steps 5 and 6. Step 5 requires the
source to match the endpoint, `conn_id` to match, and the trailer to verify.
Any verified packet, including a duplicate, refreshes `last_verified` before the
replay check. Step 6 uses the protocol crate's
[`ReplayWindow`](protocol-crate.md#6-replay-window), which is new for each
connection. A new txid, or an unseen one within 64 of the highest, is `New`. A
seen txid is `Duplicate`. Older than 64 and txid 0 are `Drop`.

- **Session responses** are cached per txid for 10 s. The cache holds at most
  256 entries (`CACHE_LIMIT`) and is cleared completely when full.
- **Duplicates** of a completed request get the cached bytes, so the replay is
  byte-identical. A duplicate of a request still pending is dropped, with no reply.
- **Handshake responses** are cached by `pc_nonce` for 10 s. The cache holds at most 64
  entries (`HANDSHAKE_CACHE_LIMIT`); the oldest is evicted first.

### 6.6 Session requests and busy handling

| Request | Behaviour |
| --- | --- |
| `PING` | `PONG` with `conn_id`, capture state and epoch. Answered during a pending change. |
| `STATUS` | `ACK` with five result bytes (section 6.8). Answered during a pending change. |
| `CONFIGURE_CAPTURE` | `NACK` `UNSUPPORTED`, whatever the body, and even while busy. |
| `START_CAPTURE` | Pending change, then `EPOCH_STARTED`. |
| `STOP_CAPTURE` | Pending change, then `ACK` with an empty result. |
| `RESTART_CAPTURE` | Same as START. |

A state change that arrives while another is pending gets `NACK` `BUSY` with the
text `another change is pending`. Otherwise it becomes the pending change, with a
due time `command_delay_ms` later. The state reads `Starting`, or `Stopping` for
STOP, and data stops at once. When the change is due, STOP moves to `Stopped`
and sends `ACK`. START and RESTART advance the epoch, set `Running`, restart the
data and send `EPOCH_STARTED`.

### 6.7 Liveness, takeover and connection end

- **Idle timeout.** `tick` ends the connection when `last_verified` is older than
  `idle_timeout_ms`. A `silent` device times out, because its packets are
  dropped before verification.
- **Takeover.** A valid handshake from any PC ends the previous connection
  (`takeover`). The old PC's packets fail the endpoint and `conn_id` checks and
  get no reply.
- **End of connection** (`end_connection`) stops data, sets `Stopped` and
  `connected = false`, increments `connections_ended`, clears the handshake
  cache, and sets the next discovery to now. Broadcasting resumes at once. The
  epoch is kept, and the ended PC is not notified.

### 6.8 Decisions where the spec is silent

Each row was checked in the source. The spec leaves these open, so the C5
firmware must match them or the spec must adopt them.

| Topic | Simulator behaviour | Where |
| --- | --- | --- |
| `STATUS` ACK payload | Five bytes: `capture_state` (u8), `epoch` (u16 LE), camera count 3 (u8), `fps` rounded and saturated to u8. | `handle_request` |
| START while running | Treated as RESTART: a new epoch, and the old run's data stops. | `begin_change`, `finish_pending` |
| Data during a pending change | `set_run(None)` for START, STOP and RESTART. No data while `STARTING` or `STOPPING`. | `begin_change` |
| Response attempt | Every response uses attempt 1, so a cached replay is identical. | `reply_session` |
| Handshake cache | Keyed by `pc_nonce`, includes rejections, cleared when a connection ends. | `on_handshake`, `end_connection` |
| Rejected handshake | Does not consume the nonce. | `accept_handshake` |
| `PROBE` rate limit | Per source `ip:port`, 100 ms. Table of 64, cleared when full. | `on_probe` |
| `DISCOVERY` txid | Counter starting at 1. Skips 0 when it wraps. | `send_discovery` |
| Epoch | Global across connections. The first START gives 1. Wraps from `0xFFFF` to 1, never 0. | `next_epoch` |
| `silent` | Ignores every control packet, `PROBE` included. Broadcasting continues. The idle timeout still runs. | `on_datagram`, `tick` |
| Liveness | A verified duplicate refreshes the idle timer. | `on_session` |
| Reply loss scope | `drop_control_reply_rate` covers handshake and session replies. `DISCOVERY` and `PROBE` answers bypass it. | `transmit` vs `send_discovery` |
| `CONFIGURE_CAPTURE` | NACK `UNSUPPORTED` even while busy. The body is ignored. | `handle_request` |
| Caches | Session responses: 10 s, capped at 256. Handshake responses: 10 s, uncapped. | `prune`, `reply_session` |
| Windows errors | `ConnectionReset` from earlier sends is ignored, like every other receive error. | `Server::run` |

## 7. Data generation

### 7.1 Synthetic content

Each camera is a pure function of the stream and the frame index. Frames are
224 x 224 grayscale. The receiver's expected output is
`codec::reconstruct(synthetic_frame(..))`, because the codec is lossy (`NEAR` = 3).

| Stream | Pattern | Why |
| --- | --- | --- |
| 0 | Diagonal gradient `(x + y) / 2 + 3t`, wrapping in `u8` and scrolling | Sharp wrap edges force escape codewords. |
| 1 | Disc of radius 30 at value 220, bouncing horizontally over `40 + y / 3` | Moving edges along a triangle-wave path. |
| 2 | Vertical bars 16 pixels wide at 50 and 190, with a `y / 16` shade, drifting sideways | Long runs with a step at each bar edge. |

The index is taken modulo 100 000 to keep the arithmetic far from overflow.

### 7.2 Encoding and sequencing

- Each camera has its own `codec::StreamEncoder`. Each 1400-byte chunk becomes one
  record payload, built with `encode_record(stream, epoch, seq, payload)`.
- Sequence numbers and frame indices start at 0 in every run and wrap at `u32`.
  A new epoch therefore begins from a clean state.
- `frames_encoded` accumulates across runs.

### 7.3 Pacing

- Stream `s` first fires at `s / 3` of the frame interval, so the cameras are
  staggered.
- A frame's `n` chunks are due at `0.85 * interval * i / n`. The last chunk leaves
  before the next frame is encoded.
- The next frame is scheduled one interval later. If the schedule falls more
  than one interval behind, it resets to now plus one interval, with no burst.
- The data loop runs about every 1 ms, so the pacing resolution is about 1 ms.

### 7.4 Fault injection order

`emit` applies these steps to each record, in order. The held record of a stream
is sent after the next record of that stream that goes out.

| Step | Fault | Effect | Counter |
| --- | --- | --- | --- |
| 1 | `drop_rate` | Return without sending. A held record stays held. | `records_dropped` |
| 2 | `bit_flip_rate` | Flip one payload bit before encoding. The CRC is computed over the damaged payload, so the receiver sees a valid record with wrong content. | `records_bit_flipped` |
| 3 | `crc_corrupt_rate` | Flip one payload bit after encoding. The CRC is stale, so the receiver's CRC check fails. | `records_crc_corrupted` |
| 4 | `reorder_rate` | Only if nothing is held for the stream: hold this record and do not send it. | `records_reordered` |
| 5 | Send | Sent to the PC data address. | `records_sent` |
| 6 | `duplicate_rate` | Sent again. | `records_duplicated` |

A zero rate consumes no randomness, because `chance` short-circuits.

### 7.5 Seeding

| Use | Source |
| --- | --- |
| Device key, nonces, session ids, `conn_id` | `rand::rng()`, the thread-local CSPRNG seeded from the OS |
| Data fault decisions and bit positions | `StdRng::seed_from_u64(config.seed)`, in the data thread |
| Control reply drops | `StdRng::seed_from_u64(config.seed ^ 0x5eed_c0de_0000_0001)`, independent of the data stream |

The seed fixes the sequence of draws, not the run. Which record gets a draw depends
on wall-clock timing, so two runs with the same seed can differ. The fault tests
assert bounds, not exact counts.

## 8. Findings

### 8.1 Bit flips can produce wrong frames

`bit_flip_rate` flips one payload bit before the record is encoded
([`data.rs`](../crates/sim/src/data.rs), `emit`). The CRC is then computed over
the damaged payload, so the record passes CRC-32 at the receiver. The fault
models corruption before the AG32 computes its CRC, for example in FPGA SRAM.

The Rice-coded stream has no redundancy inside a frame. A flipped bit can turn one
codeword into another valid codeword with a different value. The decoder cannot
detect this, so it emits a frame of the right size with wrong pixels. Predictions
read reconstructed neighbours
([codec notes, section 3](codec-crate.md#3-stream-format)), so a wrong value can
spread through the rest of the frame. A flip can also break a codeword or the
sync, and the decoder then reports a discard.

[`tests/faults.rs`](../crates/sim/tests/faults.rs), test
`bit_flips_with_a_repaired_crc_are_counted_and_bounded`, runs at rate 0.01 and
prints its counts. Three runs in this review (`--nocapture`):

| Run | Flipped records | Wrong frames | Exact frames | Discarded frames |
| --- | ---: | ---: | ---: | ---: |
| 1 | 7 | 3 | 121 | 4 |
| 2 | 7 | 3 | 118 | 4 |
| 3 | 7 | 2 | 118 | 5 |

Earlier runs gave 1, 2 and 4 wrong frames for 3, 7 and 7 flips (1/3, 2/7, 4/7).
Counts vary because each run lasts a fixed wall-clock time.

The test asserts that wrong frames do not exceed flips. That is an assumption of
the test, not a property of the stream format. It held in every observed run, but
nothing in the format guarantees it.

Context. A bit error in transit over Wi-Fi or SPI is caught by the record
CRC-32. The receiver rejects the record, the sequencer sees a loss, and the discard
rules apply ([codec notes, section 5](codec-crate.md#5-decoder)). A wrong frame
therefore needs corruption before the CRC is computed. The real fix is a per-frame
checksum generated in the FPGA and checked on the PC. That is an HDL and protocol
change, outside this crate.

### Fixed during review

- **Store write failure.** `SessionStore::issue` now returns the issued id together
  with the save result. A failed save no longer zeroes the `session_id`: the
  handshake is accepted with the real id, which stays valid in memory (a
  session-mode handshake with it works in the same instance). The failure is
  logged through the sink and counted in `SimStats::store_write_errors`. The id is
  lost on restart, because it was never persisted.
- **Handshake cache.** It holds at most 64 entries (`HANDSHAKE_CACHE_LIMIT`), and
  the oldest is evicted first, so a flood of rejected handshakes cannot grow it.
- **Socket setup.** `spawn` now configures the control socket (broadcast,
  non-blocking) and returns `SimError::Socket` on failure, so `Server::run` has no
  silent early return. The control loop polls every 1 ms instead of using
  `SO_RCVTIMEO`, because on Windows a datagram arriving as the timeout expires can
  be lost (this made the data tests fail about 1 run in 10). A failed per-run data
  socket bind is logged and counted in `SimStats::data_bind_errors`.
- **Held reorder record.** A record still held by `reorder_rate` when its run ends
  is counted in `records_dropped`, so the stats add up.
- **Burst cap.** The data thread sends at most 3 overdue records per stream per
  step, so catching up after a stall is spread out.

## 9. Tests

There are 24 `#[test]` functions and one doctest. The doctest in `lib.rs` is
`no_run`, so it compiles but does not run. `tests/common/mod.rs` holds helpers only.

| File | Tests | Covers |
| --- | ---: | --- |
| [`config.rs`](../crates/sim/src/config.rs) (unit) | 2 | Generated keys: length, alphabet, uniqueness and protocol validity. Fault rate clamping, NaN to 0. |
| [`control.rs`](../crates/sim/src/control.rs) (unit) | 2 | `next_epoch` counts from 1, wraps `0xFFFF` to 1, never 0. 128 distinct rejected handshakes keep the handshake cache at its 64-entry limit. |
| [`store.rs`](../crates/sim/src/store.rs) (unit) | 2 | LRU eviction at capacity 8 with `touch` protection. Strict 16-digit hex parsing. |
| [`synth.rs`](../crates/sim/src/synth.rs) (unit) | 1 | Frames are deterministic, differ per stream, and change with the index. |
| [`tests/control.rs`](../crates/sim/tests/control.rs) | 8 | Discovery nonces, probe answers, rate limit and filter. Key pairing and session resume. Rejection codes and check order. Retransmission gets the cached response. Forged, foreign, wrong-conn and txid-0 packets get no reply; a duplicate gets identical bytes. PING, STATUS bytes, CONFIGURE NACK, BUSY, cached EPOCH_STARTED. A store in a missing directory still issues a usable nonzero session and counts one write error. |
| [`tests/data.rs`](../crates/sim/tests/data.rs) | 2 | Exact frames for all three cameras after START. RESTART and START numbering. STOP silences data, and the epoch survives it. |
| [`tests/faults.rs`](../crates/sim/tests/faults.rs) | 4 | Drop: discards, no wrong frames. Duplicate and reorder: no effect. CRC corruption: rejected at the record layer. Bit flips: counted and bounded. |
| [`tests/lifecycle.rs`](../crates/sim/tests/lifecycle.rs) | 3 | Takeover. Idle timeout, with pings keeping the link up and broadcasting resuming. Silent mode leads to a timeout. |
| Total | 24 + 1 doctest | |

Run `cargo test -p sim` from the repository root. In the debug run used for this
review, the four integration binaries took 3.0, 1.0, 2.7 and 2.6 s, about 9.3 s
together. The owner's figure is about 12 s in debug.

Not tested directly:

- The 4-entry minimum. Only LRU at capacity 8 is covered.
- Nonce and cache expiry after 10 s, and eviction from the three-slot nonce table.
- A corrupt or unreadable store file.
- The `CACHE_LIMIT` clear and the 64-source `PROBE` table limit.
- A held reorder record discarded at run end, and a failed data socket bind.
- `STATUS` while a change is pending. `PING` is covered there.

## 10. Open items

- **C5 firmware.** The firmware still implements control v1
  ([`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md), implementation status). It must
  implement the same server behaviour as this simulator. The decisions in section
  6.8 belong in the spec or in the firmware.
- **`STATUS` layout.** The spec leaves the result bytes unspecified. The
  five-byte layout is the simulator's own choice. The PC treats the bytes as opaque.
- **`CONFIGURE_CAPTURE` body.** Also unspecified. The simulator ignores it and
  answers `UNSUPPORTED`.
- **Decisions needed.** Section 8.1 needs a protocol change, a per-frame checksum.
  The spec still has no reason code for a storage failure; the simulator
  accepts the pairing and keeps the session in memory only.
