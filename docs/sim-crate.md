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
  requests, liveness, takeover and the in-use rules.
- **The device.** The parameter model of both configure domains, the device
  actions (reboot, setup mode, factory reset, session list and revoke), the
  `DEVICE_INFO` identity and a firmware update with its self-test (sections 6.10
  to 6.12).
- **Telemetry.** Unsolicited `LOG` and `EVENT` messages (section 6.13).
- **A data source.** Three synthetic cameras, encoded with the reference encoder
  from `codec` and sent as `DATA_RECORD` datagrams, optionally encrypted
  (section 6.9). Faults can be injected on the control and the data path.

It does not model:

- the C5-to-AG32 link or the AG32. `command_delay_ms` stands in for the AG32
  latency, and every command succeeds. The simulator never sends `FAILED` or
  `TIMEOUT`;
- real cameras, the FPGA or the DVP interface. Frames are computed in software;
- Wi-Fi, lwIP or the C5 firmware, so there is no real timing or buffering;
- key storage. The device key stays in memory for the run. Only session ids are
  written to disk.
- firmware contents. An update image is accepted when its length and SHA-256
  match the announced values. The simulator never inspects the image (section
  6.12).

The implementation uses two long-lived `std::thread` workers (control and data)
and one short-lived thread per firmware upload. The sockets are `UdpSocket`s.
The control thread polls a non-blocking socket (every 1 ms), which also serves
as the timer tick. There is no async runtime. Secrets come from `rand::rng()`,
and only the fault injection is seeded.

## 2. Module map

| File | Responsibility | Main items |
| --- | --- | --- |
| [`lib.rs`](../crates/sim/src/lib.rs) | Crate root: starts the threads and the handle | `Simulator::spawn`, `SimHandle` |
| [`config.rs`](../crates/sim/src/config.rs) | Configuration, fault settings, errors, key and id helpers | `SimConfig`, `FaultConfig`, `UpdateOutcome`, `SimError`, `generate_key`, `parse_device_id`, `DEFAULT_TEST_KEY`, `DEFAULT_FIRMWARE` |
| [`control.rs`](../crates/sim/src/control.rs) | Control thread: discovery, probe, handshake, liveness, `LOG` and `EVENT`, dispatch, timers | `Server`, `Conn`, `next_epoch` |
| [`control/requests.rs`](../crates/sim/src/control/requests.rs) | Handlers of the verified session requests | `on_status`, `on_configure`, `on_device_action`, `on_update_begin` |
| [`params.rs`](../crates/sim/src/params.rs) | Parameter model of the capture and device domains, on the table in `crates/protocol/src/control/params.rs` | `ParamStore`, `Domain` |
| [`update.rs`](../crates/sim/src/update.rs) | Firmware upload thread, update record and self-test | `UpdateCtl`, `transfer` |
| [`data.rs`](../crates/sim/src/data.rs) | Data thread: scheduling, encoding, pacing, record encryption, record send, data faults | `run`, `Run` |
| [`shared.rs`](../crates/sim/src/shared.rs) | State shared by the threads and the handle | `SimStats`, `Shared`, `DataCtl` |
| [`store.rs`](../crates/sim/src/store.rs) | Session id file, LRU order, removal, hex helpers | `SessionStore`, `SESSION_CAPACITY` |
| [`synth.rs`](../crates/sim/src/synth.rs) | Deterministic synthetic camera content | `synthetic_frame` |
| [`main.rs`](../crates/sim/src/main.rs) | Command-line binary | `Args`, `build_config` |

## 3. Running it

Run from the repository root with `cargo run -p sim -- <flags>`.

| Flag | Default | Meaning |
| --- | --- | --- |
| `--key KEY` | none | Device key, 16 to 63 bytes. Required unless `--generate-key` is given. |
| `--generate-key` | off | Generates a key, prints it and uses it. Conflicts with `--key`. |
| `--device-id HEX16` | `53494dc500000001` | Device id as 16 hex digits. |
| `--name NAME` | `lunatrack-sim` | Name announced in `DISCOVERY`. |
| `--control-port PORT` | 47531 | Control UDP port, bound on all interfaces. |
| `--discovery-target IP:PORT` | `255.255.255.255:47530` | Where `DISCOVERY` is sent while idle. |
| `--session-store PATH` | none | JSON session store. Without it, sessions are kept in memory. |
| `--fps F` | 30 | Frames per second per camera. |
| `--dead-camera N` | none | Camera 0 to 2 sends no data (`NoFrames`): reconnecting 500 ms after a start, faulted 2.5 s later. May be repeated. |
| `--loose-camera N` | none | Camera 0 to 2 has a loose cable: it works for 10 s, then sends nothing for 8 s, over and over. May be repeated. |
| `--failed-camera N` | none | Camera 0 to 2 failed its bring-up (`BringUpFailed`). May be repeated. |
| `--command-delay-ms MS` | 30 | Simulated AG32 latency of START, STOP and RESTART. |
| `--idle-timeout-ms MS` | 5000 | Connection end after this long without a verified session packet. |
| `--data-encryption N` | 1 | Boot value of `DATA_ENCRYPTION`: 0 off, 1 allowed (the PC may ask), 2 required. |
| `--setup-silence-ms MS` | 3000 | Silence after `ENTER_SETUP` or `FACTORY_RESET` (no `DISCOVERY`, no `PROBE` answers). |
| `--self-test-ms MS` | 1000 | Self-test time of an updated image after `REBOOT`. |
| `--rollback-updates` | off | Makes the self-test of an updated image fail, so the update rolls back. |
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

# Encryption required from the boot, and an update whose self-test fails.
cargo run -p sim -- --key <KEY> --data-encryption 2 --rollback-updates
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
| `key` | `DEFAULT_TEST_KEY` | Device key, 16 to 63 bytes. |
| `device_id` | `DEFAULT_DEVICE_ID` | Announced in `DISCOVERY`. |
| `name` | `"lunatrack-sim"` | Announced name, at most 32 bytes. |
| `control_bind` | `0.0.0.0:47531` | Control socket address. Port 0 picks a free port. |
| `discovery_target` | `255.255.255.255:47530` | Destination of `DISCOVERY` while idle. |
| `discovery_interval_ms` | 1000 | Time between idle `DISCOVERY` sends. Must be nonzero. |
| `session_store` | `None` | Path of the session store. `None` keeps sessions in memory. |
| `fps` | 30.0 | Frames per second per camera. Finite, above 0 and at most 1000. |
| `cameras` | all `Working` | How each camera behaves (`CameraBehavior`). `NoFrames`: no records; after 500 ms of capture the AG32 leaves it out (`CAMERA_RECONNECT` 1, reconnecting in `STATUS`), and after `reconnect_ms` it faults it with `NO_FRAMES` (`CAMERA_FAULT`, fault bit and code in `STATUS`). `BringUpFailed`: faulted with `NOT_FOUND` from boot, no records, no event. `SimHandle::set_camera` changes it while running; a camera that works again joins the running epoch (`CAMERA_RECONNECT` 0). |
| `reconnect_ms` | 2500 | How long the AG32 tries to reconnect a silent camera before it faults it. |
| `command_delay_ms` | 30 | Simulated AG32 latency of START, STOP and RESTART. |
| `idle_timeout_ms` | 5000 | Connection end after this long without a verified session packet. Must be nonzero. |
| `data_encryption` | 1 | Boot value of the device setting `DATA_ENCRYPTION`: 0 off, 1 allowed, 2 required. Above 2 is refused by `validate`. |
| `setup_silence_ms` | 3000 | Silence after `ENTER_SETUP` or `FACTORY_RESET`. |
| `self_test_ms` | 1000 | Self-test time of an updated image after `REBOOT`. |
| `update_outcome` | `UpdateOutcome::Confirm` | What the self-test decides: `Confirm`, or `Rollback` (the update fails with `CAPTURE_REGRESSION`). |
| `faults` | all zero or `false` | Initial fault settings. |
| `seed` | 1 | Seed of the fault RNG. Secrets never use it. |
| `log` | `None` | Optional `LogSink` for event lines. |

`DEFAULT_TEST_KEY` is `SIMTESTKEYABCDEFGHJKMNPQRS`. It is published in the source,
so it is for tests only and must never be used on a real device. Use
`generate_key()` instead. `DEFAULT_DEVICE_ID` is the ASCII bytes `SIM` followed by
`C5 00 00 01`. `DEFAULT_FIRMWARE` (`sim-0.1.0.00000000`) is the firmware identity
the simulated C5 reports until an update replaces it. `validate` checks the key
(through `protocol::validate_device_key`), the name length (`MAX_NAME_BYTES`, 32),
`fps`, the two nonzero intervals and `data_encryption`.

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
| `set_camera(usize, CameraBehavior)` | Changes how a camera behaves, like pulling its cable or plugging it back in. |
| `send_event(Event)` | Sends an `EVENT` to the connected PC on the next tick, for notices the simulator has no other reason to send. |
| `push_log_chunk(LogChunk)` | Sends a stored-log chunk (`LOG_DATA`) to the connected PC on the next tick, as a C5 with an unconfirmed log would. |
| `stats()` | Clones the current `SimStats`. |
| `shutdown(self)` | Same as dropping the handle. |
| `Drop` | Sets the shutdown flag and joins both threads. A panicked thread is ignored. |

### 4.4 `SimStats`

| Group | Fields |
| --- | --- |
| Data | `records_sent: [u64; 3]` (duplicates included, drops excluded), `frames_encoded: [u64; 3]`, `records_dropped` (also counts a record held for reordering that was lost when its run ended), `records_duplicated`, `records_reordered`, `records_encrypted` (records encrypted before sending), `records_crc_corrupted`, `records_bit_flipped`, `data_send_errors` |
| Control | `control_dropped`, `replies_dropped`, `requests_handled`, `discoveries_sent`, `probes_answered`, `handshakes_accepted`, `handshakes_rejected`, `connections_ended`, `store_write_errors`, `data_bind_errors` |
| State | `epoch: u16` (0 until the first START), `capture_state`, `connected` |

### 4.5 Helpers and errors

| Item | Notes |
| --- | --- |
| `synthetic_frame(stream: u8, frame_index: u64)` | Pure function. Streams above 2 use the stream 2 pattern. Returns a boxed 224 x 224 array. |
| `generate_key() -> String` | 26 base32 characters (130 bits) from `rand::rng()`. |
| `parse_device_id(&str)` | Exactly 16 hex digits. |
| `SessionStore` | `open(Option<PathBuf>)`, `contains`, `issue`, `ids`, `touch`, `remove`, `remove_others`, `clear`, `len`, `is_empty`. `SESSION_CAPACITY` is 8. The removal methods back `LIST_SESSIONS` and `REVOKE_SESSION` (section 6.11). |
| `SimError` | `Key`, `Config`, `Socket`, `Store { path, reason }`, `Thread`. |
| `LogSink` | Wraps `Arc<dyn Fn(&str) + Send + Sync>`. |

## 5. Threads and data flow

| Thread | Owns | Reads | Writes |
| --- | --- | --- | --- |
| `sim-control` (`Server::run`) | Control socket, `SessionStore`, issued nonces, handshake and session caches, the active `Conn`, control RNG | `Shared.faults`, `Shared.shutdown` | `SimStats`; `DataCtl` through `set_run`; the log sink |
| `sim-data` (`data::run`) | The current `Run`: its own UDP socket, encoders, queues, held record, fault RNG, data key | `DataCtl`, `Shared.faults`, `Shared.shutdown` | `SimStats` data counters |
| `sim-update` (one per upload, `update::transfer`) | The TCP listener and the image being received | `UpdateCtl` request and token | `Record` (only while its transfer id is current); `EVENT UPDATE_PROGRESS` through the control thread |
| Caller (`SimHandle`) | Nothing | `SimStats` (cloned) | `Shared.faults`; `Shared.shutdown` on drop |

[`shared.rs`](../crates/sim/src/shared.rs) holds the state in one `Arc<Shared>`:
a `Mutex<SimStats>`, a `Mutex<FaultConfig>`, a `Mutex<DataCtl>`, an `AtomicBool`
for shutdown and the optional log sink. Locks are held for one update or copy.
Poisoned locks are read through `into_inner`.

The control thread drives the data thread through `DataCtl`. Each `set_run` bumps
`generation` and stores `Some((epoch, data_addr))` or `None`, together with the
connection's data key (`None` for plaintext). The data loop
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

A verified request that passes these checks meets the in-use rules of section
6.7 while a connection is active. Its rejects (`UPDATE_ACTIVE`, `IN_USE`) also
consume the `c5_nonce`, as an acceptance does, so a captured request cannot be
replayed. An accepted handshake takes these steps, in order: end any active
connection with the notice the rules chose, consume the `c5_nonce`, issue a
session id (key mode) or `touch`
the given one (session mode), derive `session_key` and `conn_key`, draw a random
nonzero `conn_id`, record the endpoint and data port, set the state to
`Stopped`, and send `OK` with the trailer keyed by `conn_key`. The `OK` carries `data_flags`:
bit 0 is set as the `ENCRYPT_DATA` flag and the `DATA_ENCRYPTION` policy require
(section 6.9).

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
| `STATUS` | `ACK` with the 62-byte result of the spec (section 6.8). Answered during a pending change. |
| `CONFIGURE_CAPTURE`, `CONFIGURE_DEVICE` | `ACK` with the configure result, or a `NACK` from the parameter model (section 6.10). |
| `START_CAPTURE` | Pending change, then `EPOCH_STARTED`. |
| `STOP_CAPTURE` | Pending change, then `ACK` with an empty result. |
| `RESTART_CAPTURE` | Same as START. |
| `DEVICE_INFO` | `ACK` with the device info result (section 6.11). Answered during a pending change. |
| `DEVICE_ACTION` | `ACK`, with the session list for `LIST_SESSIONS` (section 6.11). |
| `UPDATE_BEGIN` | `ACK` with the TCP port and token, or a `NACK` (section 6.12). |
| `UPDATE_STATUS` | `ACK` with the update status result (section 6.12). Answered during a pending change. |

A state change that arrives while another is pending gets `NACK` `BUSY` with the
text `another change is pending`. The state-changing requests are the spec's
list: the two configure requests, START, STOP, RESTART, `DEVICE_ACTION` and
`UPDATE_BEGIN`. Only START, STOP, RESTART and `REBOOT_AG32` take simulated AG32
time. Such a request becomes the pending change, with a due time
`command_delay_ms` later. The state reads `Starting`, or `Stopping` for STOP,
and data stops at once. When the change is due, STOP moves to `Stopped` and
sends `ACK`. START and RESTART advance the epoch, set `Running`, restart the
data and send `EPOCH_STARTED`. The other state-changing requests are answered at
once, but they still get `BUSY` while a pending change exists.

### 6.7 Liveness, takeover and connection end

- **Idle timeout.** `tick` ends the connection when `last_verified` is older than
  `idle_timeout_ms`. A `silent` device times out, because its packets are
  dropped before verification.
- **In-use rules** (`in_use_decision`), for a verified handshake while a
  connection is active, checked in this order:
  1. Session mode with the active `session_id` is accepted without `TAKEOVER`.
     From the old endpoint the old PC is silently replaced; from another
     endpoint it gets `CONNECTION_ENDING` `REPLACED`.
  2. While an update is in progress (`transfer_active`), it is rejected with
     `UPDATE_ACTIVE` (`update in progress`), even with `TAKEOVER`.
  3. Without `TAKEOVER`, it is rejected with `IN_USE`, and the reason text is
     the holder's `pc_name`, verbatim.
  4. With `TAKEOVER`, it is accepted, and the old PC gets `CONNECTION_ENDING`
     `TAKEN_OVER` carrying the new PC's name.
- **Disconnect.** `DISCONNECT` is `ACK`ed with an empty result and the
  connection ends with no notice, since the `ACK` tells the PC. It is never
  refused with `BUSY`, and a pending change dies with the connection.
- **End of connection** (`end_connection`) first sends `CONNECTION_ENDING` when
  a reason is given: idle timeout `IDLE` and encrypted `REBOOT_AG32` `REKEY`. It then stops data, sets `Stopped` and
  `connected = false`, increments `connections_ended`, clears the handshake
  cache, and sets the next discovery to now. Broadcasting resumes at once. The
  epoch is kept.
- **Restarts.** `REBOOT`, `ENTER_SETUP` and `FACTORY_RESET` answer `ACK`, then
  send `CONNECTION_ENDING` `RESTART` and hold the connection for 200 ms
  (`RESTART_DELAY`), as the C5 does (section 6.11). During the hold the
  connection and its response cache stay, so a retransmitted request gets its
  cached `ACK` and new requests are still answered; every `HANDSHAKE` is
  dropped, no `DISCOVERY` goes out, and the idle timeout waits. A second
  restarting action changes nothing. Then the connection ends with no further
  notice and the device restarts (`restart_now`).

### 6.8 Decisions where the spec is silent

Each row was checked in the source. The spec leaves these open, so the C5
firmware must match them or the spec must adopt them.

| Topic | Simulator behaviour | Where |
| --- | --- | --- |
| `STATUS` values | The 62-byte layout is the spec's. `forwarded` counts the records sent since the last START or RESTART. The C5 and AG32 error counters stay 0, the cameras read present and configured unless `cameras` makes one dead, and Wi-Fi reads -50 dBm, channel 36, HE20. | `on_status` |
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
| Reply loss scope | `drop_control_reply_rate` covers handshake and session replies, and `LOG` and `EVENT`. `DISCOVERY` and `PROBE` answers bypass it. | `transmit` vs `send_discovery` |
| Configure values | Only the parameters with an effect change behaviour. The others are stored and read back. Defaults that the hardware rounds are stored rounded, so XCLK reads 24,615 kHz by default. | `ParamStore::new` |
| Exposure rows | The row time is 2,000,000 / `XCLK_KHZ` µs (81 µs at the default), not a function of `HBLANK_PIXELS`. Exposure is rounded to whole rows. | `round_exposure` |
| Validation order | Shape and range errors (`INVALID_PARAM`) win over `DENIED`, which wins over `INVALID_STATE`. Inside a class the first offending entry is reported in `detail`. A `SET` with any invalid entry applies none. | `ParamStore::apply` |
| `RESET` with targets | Names the targets in its reply (value 0), since a full expansion would not fit in one datagram. | `reset` |
| Saved values | They stand in for NVS. `REBOOT` reloads them, so an unsaved `SET` is lost and a saved one survives. | `ParamStore::reboot` |
| Lowering `DATA_ENCRYPTION` | Needs `CONFIRM`, affects later connections only, and sends a warning `LOG` and `EVENT` `ENCRYPTION_POLICY`. | `on_configure` |
| Encrypted connection and `REBOOT_AG32` | `ACK` at once, then the connection ends and the AG32 reboots without simulated time, as the spec says. No `AG32_REBOOTED` follows, because nobody is connected then. | `on_device_action` |
| Restart silence | `ENTER_SETUP` and `FACTORY_RESET` stay silent (no `DISCOVERY`, no `PROBE` answers) for `setup_silence_ms`. `REBOOT` does not. | `restart_c5` |
| `LOG` and `EVENT` txids | One counter per connection from 1, flags 0, attempt 1. Sent once, never cached. | `send_unsolicited` |
| `UPDATE_PROGRESS` | Sent only to the connection that started the update, on each state change and for each 64 KiB received. | `pump_update_progress` |
| Update image | Any bytes with the announced length and SHA-256 are valid. The `target` is the `version` of `UPDATE_BEGIN`. Extra bytes are detected when they arrive with the last byte or within 50 ms after it. | `receive` |
| Update transfer | One thread per upload. It writes the shared record only while its transfer id is current, so a cancelled transfer cannot overwrite a newer record. | `begin`, `transfer` |
| Self-test | Runs `self_test_ms` after `REBOOT`. It ends *confirmed*, or *rolled back* with `CAPTURE_REGRESSION` when `update_outcome` is `Rollback`. A `REBOOT` during the self-test rolls back with `RESET_DURING_SELF_TEST`. | `on_restart`, `tick` |
| Caches | Session responses: 10 s, capped at 256. Handshake responses: 10 s, capped at 64. | `prune`, `reply_session` |
| Windows errors | `ConnectionReset` from earlier sends is ignored, like every other receive error. | `Server::run` |

### 6.9 Data encryption

The C5 encrypts data records of a connection that asked for them, as the spec
describes in [`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md#data-encryption) and
[`DATA_RECORD.md`](../spec/v2/DATA_RECORD.md#encryption).

- **Negotiation.** The handshake's `ENCRYPT_DATA` flag and the `DATA_ENCRYPTION`
  policy (0 off, 1 allowed, 2 required) set bit 0 of `data_flags` in the accepted
  response. The policy is read at the handshake. A later change does not alter
  the flags of a connection that is already up.
- **Key.** The record key is `HMAC-SHA256(conn_key, "FV2DK")[:16]`, derived when
  the connection is accepted. It is not stored.
- **Records.** Bytes 14 to 1,417 are encrypted with AES-128 in counter mode, and
  flag bit 0 of the header is set. The CRC is computed first, over the plaintext,
  as the AG32 does it. A record whose CRC is corrupted on purpose (section 7.4)
  therefore still fails the check after the receiver decrypts it.
- **Counter blocks.** The spec requires the C5 to end an encrypted connection
  before a counter block would repeat. The simulator ends it on `REBOOT_AG32`
  as the spec says; its epoch wraps only after 65,535 starts, and sequence
  numbers wrap at 2^32, which no run reaches, so it does not end it for those.
- **Counter.** `SimStats::records_encrypted` counts the records encrypted before
  sending. A duplicate is the same bytes, so it is counted once.

Tests: [`tests/encryption.rs`](../crates/sim/tests/encryption.rs), four tests.

### 6.10 Parameters

The simulator keeps the values of the capture and device domains of
[`CONFIG_PARAMS.md`](../spec/v2/CONFIG_PARAMS.md) and implements the four
operations of `CONFIGURE_CAPTURE` and `CONFIGURE_DEVICE`:

- `GET` returns the values in effect. A parameter `0xFF` expands to every
  parameter of the target, including the read-only ones.
- `SET` validates every entry, applies none if one is invalid, and changes the
  values in effect. A change to a *stopped* parameter needs capture `STOPPED`,
  otherwise the reply is `INVALID_STATE`.
- `SAVE` stores the values of its domain as the boot defaults. Entries limit it to the named targets and parameters, and the other saved values stay; naming one of `ROI_SCALE`, `ROI_X` and `ROI_Y` names all three.
- `RESET` restores the factory values, or those of the named targets.

Only a few parameters have an effect on the simulated device:

| Parameter | Effect |
| --- | --- |
| `DATA_ENCRYPTION` | The policy of section 6.9. |
| `DISCOVERY_ENABLE` | Off stops the idle `DISCOVERY` broadcast. `PROBE` still gets an answer. |
| `DEVICE_NAME` | Validated, and announced in `DISCOVERY`. |
| `LOG_FORWARD`, `LOG_LEVEL_C5`, `LOG_LEVEL_AG32` | Which `LOG` lines are sent (section 6.13). |
| `DEBUG_ENABLE` | Needed by `RAW_REG`. |

All the others are stored and read back. Nothing reaches a sensor or an AG32, and
the only hardware rounding modelled is the one in the decisions table of section
6.8. The values of the other parameters are therefore not evidence of hardware
behaviour.

Tests: [`tests/configure.rs`](../crates/sim/tests/configure.rs), eight tests. The
parameter unit tests are in [`params.rs`](../crates/sim/src/params.rs).

### 6.11 Device actions and device info

`DEVICE_INFO` reports the device id, the uptime, the reset reason (power-on), no
faults, the firmware identity (`DEFAULT_FIRMWARE` until an update replaces it),
the AG32 identity and UART version, the device name and the image flags of the
update. The AG32 values are fixed placeholders.

`DEVICE_ACTION` handles the spec's actions as follows:

| Action | Simulator behaviour |
| --- | --- |
| `REBOOT` | `ACK`, then `CONNECTION_ENDING` `RESTART`, then the connection ends. The saved settings are reloaded. |
| `REBOOT_AG32` | Plaintext connection: `ACK` at once; capture stops and, after the simulated AG32 time, the AG32 boot is announced with `EVENT` `AG32_REBOOTED` and a `LOG` line. The connection stays up. Encrypted connection: `ACK` at once, then `CONNECTION_ENDING` `REKEY` and the end (section 6.9). |
| `ENTER_SETUP` | `ACK`, then `CONNECTION_ENDING` `RESTART` and the end, and the simulator is silent for `setup_silence_ms`. |
| `FACTORY_RESET` | Needs `confirm` = `0x4D524643` (`CFRM`), otherwise `DENIED`. Then `ACK`, `CONNECTION_ENDING` `RESTART` and the end, the session store is cleared and the settings return to their defaults. The device key stays. The simulator is silent for `setup_silence_ms`. |
| `LIST_SESSIONS` | `ACK` with `total` (u8), then per session its id, `idle_s` (u32) and the `current` flag. The store holds at most `SESSION_CAPACITY` (8). |
| `REVOKE_SESSION` | A zero id removes every session except the current one. Revoking the current session is `INVALID_PARAM`. |
| anything else | `NACK` `UNSUPPORTED`. |

Tests: [`tests/device.rs`](../crates/sim/tests/device.rs), eight tests.

### 6.12 Firmware update

The simulator follows the update flow of the spec ([`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md#update_begin)):

1. `UPDATE_BEGIN` with the image length, the SHA-256 and a version string. It is
   refused with `INVALID_STATE` unless capture is `STOPPED`, and with
   `UPDATE_ACTIVE` while another transfer runs. A length above 1,900,000 bytes is
   `INVALID_PARAM`. A length of 0 cancels a pending update. The `ACK` carries a
   TCP port and a random 16-byte token.
2. The upload thread accepts one connection on the port within 10 s. It checks the
   token, reads exactly the announced length, and compares the SHA-256. A wrong
   token, a wrong length, a timeout (10 s without a connection or without data)
   and a SHA-256 mismatch each fail the transfer, and `UPDATE_STATUS` reports why.
3. A verified image is *ready*. The PC sends `REBOOT`, the simulator restarts and
   the self-test runs for `self_test_ms`. The image ends *confirmed*, with its
   version as the new identity, or *rolled back* when `update_outcome` is
   `Rollback`.
4. A `REBOOT` during the self-test rolls the update back. A new `UPDATE_BEGIN`
   replaces the update record.

`UPDATE_STATUS` reads the current transfer, or, after the restart, the record of
the last update. `EVENT` `UPDATE_PROGRESS` goes to the connection that started the
update.

The simulator never looks inside the image. A file of the right length and digest
is a valid image, so the tests use plain bytes.

Tests: [`tests/update.rs`](../crates/sim/tests/update.rs), six tests. The self-test
unit tests are in [`update.rs`](../crates/sim/src/update.rs).

### 6.13 LOG and EVENT

The C5 sends unsolicited messages, which the PC does not acknowledge.

- **`LOG`.** The simulator sends lines of the C5 and AG32 sources selected by
  `LOG_FORWARD`, at or above the levels `LOG_LEVEL_C5` and `LOG_LEVEL_AG32`. Text
  is cut to 200 bytes on a character boundary.
- **`EVENT`.** The simulator sends `AG32_REBOOTED` (after `REBOOT_AG32`),
  `ENCRYPTION_POLICY` (when the policy is lowered), `UPDATE_PROGRESS`,
  `CAMERA_RECONNECT` and `CAMERA_FAULT` (a `NoFrames` camera). The other event
  kinds of the spec are not produced.
- **Numbering.** `LOG` and `EVENT` share a per-connection txid counter from 1,
  with flags 0 and attempt 1, independent of the request txids. A lost copy is not
  retransmitted, and a `drop_control_reply_rate` loss removes it as well.

Tests: [`tests/events.rs`](../crates/sim/tests/events.rs), two tests.

## 7. Data generation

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
| 3 | Encryption | On an encrypted connection, bytes 14 to 1,417 are encrypted with the connection's data key, after the CRC is computed over the plaintext (section 6.9). | `records_encrypted` |
| 4 | `crc_corrupt_rate` | Flip one payload bit after encryption. The CRC is stale, so the receiver's CRC check fails after it decrypts the record. | `records_crc_corrupted` |
| 5 | `reorder_rate` | Only if nothing is held for the stream: hold this record and do not send it. | `records_reordered` |
| 6 | Send | Sent to the PC data address. | `records_sent` |
| 7 | `duplicate_rate` | Sent again. | `records_duplicated` |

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

There are 68 `#[test]` functions (14 unit tests and 54 in `tests/`) and one
doctest. The doctest in `lib.rs` is `no_run`, so it compiles but does not run.
`tests/common/mod.rs` holds helpers only.

| File | Tests | Covers |
| --- | ---: | --- |
| [`config.rs`](../crates/sim/src/config.rs) (unit) | 2 | Generated keys: length, alphabet, uniqueness and protocol validity. Fault rate clamping, NaN to 0. |
| [`control.rs`](../crates/sim/src/control.rs) (unit) | 3 | `next_epoch` counts from 1, wraps `0xFFFF` to 1, never 0. 128 distinct rejected handshakes keep the handshake cache at its 64-entry limit. `LOG` text is cut on a character boundary. |
| [`params.rs`](../crates/sim/src/params.rs) (unit) | 3 | XCLK rounds like the PLL divider, exposure rounds to whole rows, factory values are rounded. |
| [`store.rs`](../crates/sim/src/store.rs) (unit) | 3 | LRU eviction at capacity 8 with `touch` protection. Strict 16-digit hex parsing. Removal of one id, of all but one, and `clear`. |
| [`synth.rs`](../crates/sim/src/synth.rs) (unit) | 1 | Frames are deterministic, differ per stream, and change with the index. |
| [`update.rs`](../crates/sim/src/update.rs) (unit) | 2 | A self-test confirms the new identity. A restart during the self-test rolls back. |
| [`tests/control.rs`](../crates/sim/tests/control.rs) | 8 | Discovery nonces, probe answers, rate limit and filter. Key pairing and session resume. Rejection codes and check order. Retransmission gets the cached response. Forged, foreign, wrong-conn and txid-0 packets get no reply; a duplicate gets identical bytes. PING, STATUS (62-byte result), BUSY, cached EPOCH_STARTED. A store in a missing directory still issues a usable nonzero session and counts one write error. |
| [`tests/configure.rs`](../crates/sim/tests/configure.rs) | 12 | Wildcard GET, rounding on SET, invalid entries apply nothing, stopped parameters, lowering `DATA_ENCRYPTION` needs `CONFIRM`, `RAW_REG` needs `DEBUG_ENABLE`, SAVE and RESET, and the device name in `DISCOVERY`. |
| [`tests/device.rs`](../crates/sim/tests/device.rs) | 8 | `DEVICE_INFO`, list and revoke sessions, `REBOOT_AG32`, `REBOOT`, the setup silence, `FACTORY_RESET` with `CONFIRM`, discovery disabled while `PROBE` still answers, unknown action. |
| [`tests/encryption.rs`](../crates/sim/tests/encryption.rs) | 4 | `data_flags` per policy and request flag. Encrypted records decrypt and parse. A plaintext connection sends plaintext. A lowered policy needs `CONFIRM` and affects only later connections. |
| [`tests/data.rs`](../crates/sim/tests/data.rs) | 2 | Exact frames for all three cameras after START. RESTART and START numbering. STOP silences data, and the epoch survives it. |
| [`tests/faults.rs`](../crates/sim/tests/faults.rs) | 4 | Drop: discards, no wrong frames. Duplicate and reorder: no effect. CRC corruption: rejected at the record layer. Bit flips: counted and bounded. |
| [`tests/lifecycle.rs`](../crates/sim/tests/lifecycle.rs) | 10 | Takeover with the `TAKEN_OVER` notice. `IN_USE` naming the holder, and a refused nonce that stays consumed. `DISCONNECT` freeing the device at once, also while a change is pending. `REPLACED` for a copied session, `IDLE` and `RESTART` notices. A takeover refused during an update. Idle timeout, with pings keeping the link up and broadcasting resuming. Silent mode leads to a timeout. |
| [`tests/cameras.rs`](../crates/sim/tests/cameras.rs) | 3 | A camera that goes silent is reported as reconnecting, faulted when that fails, and streams again in the same epoch once it works. A silent camera reads working until a start, is reported and faulted once, sends no record, and is found again after an AG32 reboot. A camera that failed its bring-up shows the fault bit in `STATUS` and is not announced. |
| [`tests/events.rs`](../crates/sim/tests/events.rs) | 2 | `LOG` and `EVENT` have their own increasing txids. `LOG` follows the forward mask and the level. |
| [`tests/update.rs`](../crates/sim/tests/update.rs) | 6 | A full update ends confirmed with the new identity. A wrong SHA-256 fails it. A bad token or length fails the transfer. `UPDATE_BEGIN` checks and cancel. A failing self-test rolls back and keeps the identity. A reboot during the self-test rolls back. |
| Total | 68 + 1 doctest | |

Run `cargo test -p sim` from the repository root. The integration binaries now
number ten. The run times of the earlier review (about 9 s for the four binaries
it had) predate these files and were not measured again.

Not tested directly:

- The 4-entry minimum. Only LRU at capacity 8 is covered.
- Nonce and cache expiry after 10 s, and eviction from the three-slot nonce table.
- A corrupt or unreadable store file.
- The `CACHE_LIMIT` clear and the 64-source `PROBE` table limit.
- A held reorder record discarded at run end, and a failed data socket bind.
- `STATUS` while a change is pending. `PING` is covered there.

## 10. Open items

- **C5 firmware.** The firmware implements control v2
  ([`CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md), implementation status). Sections
  6.8 to 6.13 record the simulator's own decisions where the spec is silent; this
  document records no comparison of them with the firmware.
- **Simulated values.** The C5 and AG32 counters, the Wi-Fi fields and most
  parameters have no hardware behind them (sections 6.8 and 6.10). The PC must not
  treat them as measurements.
- **Decisions needed.** Section 8.1 needs a protocol change, a per-frame checksum.
  The spec still has no reason code for a storage failure; the simulator
  accepts the pairing and keeps the session in memory only.
