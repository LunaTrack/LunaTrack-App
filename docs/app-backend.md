# `client` crate and Tauri backend: code review notes (M5)

A reviewer's guide to [`crates/client`](../crates/client), the PC networking core, and to the Tauri layer in [`src-tauri`](../src-tauri). It is checked against the source and the tests. The control and data protocols are in [`spec/v2/CONTROL_UDP.md`](../spec/v2/CONTROL_UDP.md) and [`spec/v2/DATA_RECORD.md`](../spec/v2/DATA_RECORD.md). The sibling notes are [`codec-crate.md`](codec-crate.md), [`protocol-crate.md`](protocol-crate.md) and [`sim-crate.md`](sim-crate.md).

Terminology follows the repository: the **client** is the PC, the **server** is the C5. Section 10 is the contract the Svelte frontend (M6) is built against.

## 1. Purpose and scope

The M5 milestone delivers two things.

- **`client`** is a library with no UI dependency. It finds C5 devices, pairs with them, keeps an authenticated control session, and decodes the three camera streams into 224 x 224 grayscale frames.
- **`src-tauri`** wraps `client::Client` for a Tauri 2 window. It exposes commands, forwards every `ClientEvent` as a Tauri event, and sends frames as raw binary over a channel.

The Svelte frontend (M6) uses these commands, and M7 drove them end to end; see [frontend.md](frontend.md) and [e2e.md](e2e.md).

```text
 Svelte UI (M6)
   |  invoke("<command>", args)          ^  listen("client-event")  { type, data }
   |  Channel<ArrayBuffer> (frames)      |
   v                                     |
 Tauri layer  src-tauri/src
   commands.rs  --> state.rs AppState --> client::Client   (Arc, behind Mutex<Option>)
   frames.rs    FrameHub thread  <-- frame channel <-- client's forwarder
   lib.rs       forward_events task: Client::subscribe() --> app.emit("client-event")
   |
 client::Client  crates/client/src/session.rs
   |- Discovery      UDP 47530 (PC discovery port), DISCOVERY in;
   |                 UDP ephemeral (probe socket), PROBE out, unicast DISCOVERY in
   |- ControlClient  UDP ephemeral, C5 control port 47531, handshake + requests
   |- DataReceiver   UDP ephemeral (announced as data_port), records in
   |- Registry       devices.json in the state directory
   v
 C5 (server)  or  sim::Simulator (embedded-sim feature, dev only)
```

## 2. `client` module map

| File | Contents |
| --- | --- |
| [`lib.rs`](../crates/client/src/lib.rs) | Crate docs and the public re-exports. Modules `packets`, `receiver`, `supervisor` and `util` are private. |
| [`config.rs`](../crates/client/src/config.rs) | `ClientConfig`, `Timing`, `DEFAULT_DISCOVERY_PORT`, `DEFAULT_CONTROL_PORT`. |
| [`error.rs`](../crates/client/src/error.rs) | `ClientError`. It serializes to its `Display` text, which keeps the protocol's names; `user_text` says the error for the UI. `reason_name` maps a reason code to its spec name. |
| [`packets.rs`](../crates/client/src/packets.rs) | DEBUG lines for control packets and drops (section 11.6). Private. |
| [`events.rs`](../crates/client/src/events.rs) | UI-facing types: `ClientEvent`, `DeviceView`, `SessionState`, `SessionView`, `StatsView`, `StreamStatsView`, `ControlStatsView`, `LeftOutReason`, `StatusView`, `CameraStatusView`, `StatusCountersView`, `DeviceEvent`, `LogLine`, `LogLevel`, `CaptureView`, `FrameUpdate`. |
| [`registry.rs`](../crates/client/src/registry.rs) | `Registry` (the `devices.json` file), `KnownDevice`, `format_device_id`, `parse_device_id`, `format_session_id`, `parse_session_id`. |
| [`encryption.rs`](../crates/client/src/encryption.rs) | `Client::set_encryption_policy` and `connect_without_encryption`; `PolicyOutcome`, `SessionEntryView`. |
| [`discovery.rs`](../crates/client/src/discovery.rs) | `Discovery`: the discovery and probe sockets, the table of heard devices, probes and fresh nonces. |
| [`control.rs`](../crates/client/src/control.rs) | `ControlClient`: the control socket, handshakes, session requests, pending-txid routing. `Connection`, `Credential`, `HandshakeParams`, `Established`, `RequestResult`. |
| [`receiver.rs`](../crates/client/src/receiver.rs) | `DataReceiver`: the data socket, the receiver thread, three decode workers and the frame forwarder. |
| [`session.rs`](../crates/client/src/session.rs) | `Client` (the public entry point) and `Inner`: the session state machine, connect, pair, capture operations, views. |
| [`supervisor.rs`](../crates/client/src/supervisor.rs) | Background tasks: device list, auto-connect, restart handling, stats and the per-connection ping loop. |
| [`util.rs`](../crates/client/src/util.rs) | Hex helpers, `unix_ms`, `random_bytes`, `truncate_utf8`, `lock` (ignores poisoning), `ShutdownTrigger` and `Shutdown`. |

Public re-exports (`lib.rs`) are: `Client`, `ClientConfig`, `Timing`, the two default ports, `ClientError`, `reason_name`, every event and view type, `KnownDevice`, `Registry`, `format_device_id` and `parse_device_id`. The UI uses only `Client` and the event and view types.

## 3. Configuration

### 3.1 `ClientConfig`

| Field | Default | Meaning |
| --- | --- | --- |
| `discovery_bind` | `0.0.0.0:47530` | Where broadcast `DISCOVERY` is received. `PROBE`s go out from a second socket on the same address with an ephemeral port. |
| `probe_target` | `255.255.255.255:47531` | Destination of broadcast `PROBE`s. |
| `control_bind` | `0.0.0.0:0` | Local control socket. Port 0 picks a free port. |
| `data_bind` | `0.0.0.0:0` | Local data socket. The bound port is announced to the C5 as `data_port`. |
| `pc_name` | `COMPUTERNAME`, else `HOSTNAME`, else `lunatrack-pc` | Name sent in the handshake, truncated to 32 bytes. |
| `encrypt_data` | `true` | Asks for encrypted data records in the handshakes with a device not paired yet, and at every pairing; a paired device has its own flag. A connection that comes up plaintext is then refused (section 6.6). |
| `ping_interval_ms` | `1000` | Interval between `PING`s. |
| `offline_after_missed_pings` | `3` | Missed `PONG`s in a row before the device counts as offline. |
| `pipeline` | `PipelineConfig::default()` | Sequencer and loss-policy tunables. See [codec notes, section 6](codec-crate.md#6-stream-loss-monitor) and [protocol notes, section 7](protocol-crate.md#7-sequencer). |
| `frame_rate_limit_hz` | `30.0` | Per-stream maximum rate of frames handed to the UI. Zero or non-finite disables the limit. |
| `state_dir` | `.` | Directory of `devices.json`. The Tauri layer overrides it (section 11). |
| `timing` | `Timing::default()` | Timers and limits (3.2). |

Ports are the only addresses that come from configuration. The spec ports are the defaults. The data port is ephemeral and never configured.

### 3.2 `Timing`

| Field | Default | Meaning |
| --- | --- | --- |
| `retransmit_ms` | `[100, 200, 400, 800, 1600]` | Wait after each transmission of a handshake or request. The length is the number of transmissions. The total wait is 3.1 s. |
| `reconnect_interval_ms` | `2000` | Pause between automatic connection attempts, and between probes while idle or offline. |
| `nonce_max_age_ms` | `2000` | Oldest `DISCOVERY` whose nonce a handshake may use. A C5 keeps its last three nonces, about 3 s at 1 Hz, so older ones are refreshed first. |
| `discovery_expiry_ms` | `5000` | A device unseen for this long leaves the table. |
| `discovery_wait_ms` | `3000` | How long a handshake waits for a usable `DISCOVERY`. |
| `stats_interval_ms` | `100` | Interval of `Stats` events. The loop clamps it to at least 10 ms. |
| `summary_interval_ms` | `10000` | Interval of the INFO capture summary in the log while capturing (section 11.6). Clamped to at least 10 ms. |
| `resume_max_off_ms` | `10000` | Longest time without power after which capture goes on by itself (section 7.4). |

### 3.3 What is configurable

Only Rust code can change `ClientConfig`. The Tauri layer uses `ClientConfig::default()` and sets only `state_dir`, so the UI cannot change ports or timers, and there is no environment override. The test helper in `crates/client/tests/common/mod.rs` shortens the timers and binds to loopback.

## 4. Threading model

### 4.1 Tokio tasks

| Task | Spawned by | Owns and does |
| --- | --- | --- |
| Discovery receive loop | `Discovery::start` | Receives `DISCOVERY` on the discovery socket, updates the table, prunes entries every 500 ms. |
| Control read loop | `ControlClient::start` | Receives every datagram on the control socket and routes it (4.3). |
| `devices_loop` | `supervisor::spawn_all` | On each discovery change, updates the idle state and publishes `Devices`. |
| `auto_connect_loop` | `supervisor::spawn_all` | Runs on each `DISCOVERY` and on each reconnect tick. Probes known devices while idle or offline and starts automatic connections (7.3). |
| `notice_loop` | `supervisor::spawn_all` | Handles restart notices from the receiver one at a time (7.4). |
| `stats_loop` | `supervisor::spawn_all` | Computes per-second rates and emits `Stats` when the values change. |
| `ping_loop` | `Inner::finish_connect`, one per connection | Sends `PING`s, reconciles the capture state, declares the device offline (6.4). Aborted by `teardown`. |
| Event forwarder (Tauri) | `lib.rs::forward_events` | Reads `Client::subscribe()` and calls `app.emit("client-event", ...)`. Lives in `src-tauri`. |

The discovery and control read loops are started in `Client::start`. The four supervisor tasks are started in `supervisor::spawn_all`. All six handles are kept in `Inner::tasks`. `Client::shutdown` aborts them and waits for them.

### 4.2 OS threads (data plane)

| Thread | Owns | Loop |
| --- | --- | --- |
| `client-receiver` | The data socket and `ReceiveFront` (the reorder front). | Drains the socket in bursts of at most 512 datagrams, handles `Command`s first, ticks every 5 ms (`front.poll` and worker ticks), handles worker restart reports, sleeps 1 ms when the socket is empty. |
| `client-decode-0`, `-1`, `-2` | One `StreamPipeline` each (decoder and loss monitor for one camera). | Receives `WorkerMsg` (`Start`, `Stop`, `Exclude`, `Reset`, `Event`, `Tick`, `Shutdown`). Calls the frame tap (set by `Client::set_frame_tap`) on each decoded frame, then writes frames into the shared frame slots. |
| `client-frames` | The frame slots and the bounded channel to the UI. | Forwards the newest frame per stream, paced (4.4). |
| `frame-forwarder` (Tauri) | The client's frame receiver. | Packs each frame and sends it to the current subscriber (section 10.4). Lives in `src-tauri/src/frames.rs`. |

### 4.3 Channels

| Channel | Type | Between |
| --- | --- | --- |
| Event bus | `tokio::sync::broadcast`, capacity 256 | `Inner` and every subscriber. |
| Notices | `tokio` unbounded `mpsc` | `ReceiverThread` and `notice_loop`. |
| Receiver commands | `std::sync::mpsc` | `DataReceiver` handle and `client-receiver`. Carries `SetPeer`, `StartEpoch`, `Stop`, `Shutdown`. |
| Worker messages | `std::sync::mpsc`, one per worker | `client-receiver` and each worker. |
| Restart reports | `std::sync::mpsc` | Workers and `client-receiver`. Each report carries the run's generation. |
| Frame slots | `Mutex` plus `Condvar`, one slot per stream | Workers (offer) and `client-frames` (take). |
| Frame channel | `std::sync::mpsc::sync_channel`, depth 4 | `client-frames` and the Tauri `frame-forwarder`. |
| Control routing | `oneshot` per request; `mpsc` for handshake replies | Read loop and the requesting task. |
| Shutdown | `tokio::sync::watch` | Every task and loop. |
| Discovery signals | `watch` counters `heard` and `changes` | Discovery and the supervisor tasks. |

The control and session state use `std::sync::Mutex` values that are never held across an `await`. Operations that span awaits use `tokio::sync::Mutex`: the `op_lock` for connection changes and the state lock for capture changes.

### 4.4 Latest-frame, rate limit and back-pressure

- **Decoding never waits for the UI.** A worker calls `FrameSlots::offer`, which replaces the undelivered frame of its stream. The replaced frame increments `frames_superseded`.
- **Pacing.** `client-frames` sends a stream's frame only if at least `1 / frame_rate_limit_hz` has passed since that stream's last send (33 ms at the default 30 Hz). It waits up to 2 ms when nothing is due, or until woken.
- **Full channel.** If `try_send` finds the channel full, the frame goes back into its slot, unless a newer frame already took the slot. In that case it counts as superseded.
- **No receiver.** If the channel is disconnected, the frame is dropped and not counted as forwarded. Decoding goes on.
- **Tauri side.** `frame-forwarder` drains the channel as fast as it can. If no subscriber is set it drops frames without copying them. The client's `frames_forwarded` counter has already counted them by then, so it counts frames handed to the Tauri layer, not frames the webview received.
- **Events.** The broadcast has capacity 256. A slow subscriber gets `Lagged`, which the Tauri layer logs as a warning. Events are not replayed.
- **Change suppression.** `Devices` and `Session` are sent only when the value differs from the last one sent. `Stats` is sent only when it differs. The rate of `Stats` is at most 10 Hz.

### 4.5 Windows socket notes

- The receiver polls non-blocking sockets. It does not use `SO_RCVTIMEO`. The comment in `receiver.rs` says a datagram can be lost when a receive timeout expires on Windows.
- Windows reports an ICMP "port unreachable" from an earlier send as `ConnectionReset` on the next receive. The discovery, control and data receive loops all ignore that error.
- The data socket asks for a 4 MiB receive buffer (`SO_RCVBUF`). Three cameras burst at once. The OS may clamp the value, which is only logged as a warning.
- The discovery socket sets `SO_REUSEADDR` and `SO_BROADCAST`. See section 14 for what that means for a second instance.

## 5. Discovery and device registry

### 5.1 Discovery table

`Discovery` keeps one `DiscoveredDevice` per device id:

| Field | Meaning |
| --- | --- |
| `device_id`, `name` | From the `DISCOVERY`. |
| `addr` | Source of the `DISCOVERY`, which is the C5 control endpoint. |
| `active` | The C5 currently serves a PC. |
| `last_seen` | Arrival time of the latest `DISCOVERY`. |
| `nonce` | Nonce of the latest `DISCOVERY`. |
| `nonce_spent` | Set after a handshake uses the nonce. Cleared by the next `DISCOVERY`. |

- **Updates.** Each valid `DISCOVERY` replaces the entry. The `heard` counter moves on every `DISCOVERY`. The `changes` counter moves when a device appears or disappears, or when its name, address or `active` flag changes.
- **Expiry.** Every 500 ms the table drops entries with `last_seen` older than `discovery_expiry_ms`.
- **Forget.** `Discovery::forget` removes an entry. `go_offline` calls it, because the old `active` flag says nothing about who holds the device after a loss.
- **Probes.** `probe()` broadcasts a `PROBE` with a zero filter to the probe target. `probe_at(target, filter)` sends one to a given address. Probes leave from the probe socket, which has an ephemeral port of its own, and the C5 answers there with a unicast `DISCOVERY`. The discovery port is shared (`SO_REUSEADDR`) by every app instance on the machine, and the OS hands a unicast datagram to only one of them. With a shared source port, an answer could reach another instance, so a second instance could never get a nonce from a device that serves the first one and has stopped broadcasting. Both sockets feed the same table.
- **`fresh_offer`.** It returns the entry if its nonce is unspent and no older than `nonce_max_age_ms`. Otherwise it probes the device's known address, the registry's `last_addr` (the hints), and the probe target. It repeats this every 300 ms until a new `DISCOVERY` arrives or `discovery_wait_ms` (3 s) passes, which returns `DeviceNotFound`.

### 5.2 `DeviceView` merge

`Inner::device_views` (in `session.rs`) builds the list the UI sees, keyed by device id:

1. Each registry entry becomes a view with `paired = true`, `discovered = false`, `addr` from `last_addr`, and `lastSeenUnixMs` from the registry.
2. Each discovered device overlays its entry, or creates one with `paired = false` and `autoConnect = false`. Its `name`, `addr`, `active` and `discovered` replace the registry values. `lastSeenUnixMs` is the wall-clock time of the last `DISCOVERY`.
3. The device id of the session, when the state is `Connected` or `Recovering`, sets `connected = true` and `active = true`. `needsPairing` comes from the session's set.
4. `inUseBy` is the holder named by the device's last `IN_USE` refusal (`SessionData.in_use`), shown only while the device is `active` and not connected to this client, so a stale name needs no clearing. A successful connection removes the entry.

`Offline` is not `connected`. A recovering device still counts as connected.

### 5.3 Registry file

`devices.json` in the state directory, written by `Registry` in `registry.rs`:

```json
{
  "version": 1,
  "devices": [
    {
      "device_id": "53494dc500000001",
      "name": "lunatrack-sim",
      "session_id": "16 hex digits",
      "session_key": "64 hex digits",
      "last_addr": "127.0.0.1:47531",
      "last_seen_unix_ms": 1760000000000,
      "auto_connect": true,
      "encrypt_data": true
    }
  ]
}
```

- The file uses snake_case names. The events use camelCase. Nothing in the registry has a serde rename.
- `auto_connect` and `encrypt_data` default to `true` when missing. Malformed hex, a bad address or a missing field makes the whole file an error.
- A repeated `device_id` keeps its last entry.
- **Atomic write.** `save` writes `devices.json.tmp` and renames it over the target. If either step fails, the temporary file is removed. Every mutator (`upsert`, `remove`, `set_auto_connect`, `set_encrypt_data`) changes memory first. A failed save leaves the change in memory for the rest of the run, and the error is logged.
- **Damaged file.** `open` returns `ClientError::Registry` and does not touch the file, so the stored sessions are not silently destroyed.
- **Plaintext session key.** The `session_key` is stored in plaintext, as the registry's module doc states. Anyone who can read the file can resume the session. Section 14 lists this as open.
- **Device key never stored.** `pair` validates the key length (16 to 63 bytes), uses it for the handshake, and drops it. Only the derived session key is written. `pairing.rs` checks that the file does not contain the key.

### 5.4 `auto_connect`, `needs_pairing` and `suppressed`

- `auto_connect` is a registry flag per device. Only registry devices with the flag set are candidates for automatic connection. `set_auto_connect` changes it and saves. A new pairing takes the flag from the existing entry, or `true`.
- `needs_pairing` is a session set (not persisted). A session handshake that fails with `BAD_PROOF` or `UNKNOWN_SESSION` adds the device. Such a rejection is unauthenticated, so the code keeps the stored session and only flags the device. The set is cleared on a successful connection or on `forget`. While the flag is set, automatic connection skips the device. The user must pair again with the key.
- `suppressed` is also a session set (not persisted). `disconnect` and a `CONNECTION_ENDING` of `TAKEN_OVER` or `REPLACED` add the device, so there is no automatic reconnect. `connect` removes it.

## 6. Control client

### 6.1 Handshake (`ControlClient::handshake`, `session::Inner::handshake`)

`control.rs` sends one handshake and waits for an answer:

- The client makes a random `pc_nonce` once per handshake. Every retransmission reuses it, with txid `1` (`HANDSHAKE_TXID`). The attempt number in the header counts from 1.
- **Key mode** (pairing): the secret is the device key, the session id is the default (zero), and the packet is authenticated with the key.
- **Session mode** (reconnect): the secret is the stored session key, and the session id is the stored one.
- Replies are accepted only from the source address of the handshake's server. The txid must be `1`.
- A rejection (`accepted = false`) is returned as `ClientError::Rejected`. It carries no tag, so the caller treats it as advisory. `Inner::handshake` turns an `IN_USE` rejection into `ClientError::InUse { holder }`, whose holder is the reject's `reason_text` (the holder's `pc_name`).
- **Takeover.** `pair` and `connect` take `takeover: bool`, which sets the handshake's `TAKEOVER` flag. Only the user sets it, after confirming; automatic connection never does. Without it a device held by another PC answers `IN_USE` (the C5 decides this only after the proof verifies, and the refusal spends the nonce, so the forced retry takes a fresh one). The same session reclaiming its own connection needs no flag.
- An accept needs `conn_id != 0`. In key mode the C5 must issue a non-zero session id, and the session key is derived from the device key, the device id and that session id. In session mode the C5 must echo the stored session id, and the stored key is reused.
- The connection key is derived from the session key, the C5 nonce and the PC nonce. The accept is trusted only if `verify_message` passes under that key. Anything else is ignored, and the wait continues.
- On success the connection is installed. Installing a connection fails every pending request of the old one.
- **Nonce freshness.** `Inner::handshake` takes a fresh offer with `fresh_offer` (5.1) before each attempt, and marks the nonce as spent after every attempt, whatever the answer. A `STALE_NONCE` rejection causes a retry with a new nonce. There are at most `HANDSHAKE_TRIES = 3` attempts. Other rejections are returned at once.
- Handshakes are serialized by `handshake_lock`.

### 6.2 Session requests (`ControlClient::request`, `transact`)

- A `Connection` holds the C5 endpoint, `conn_id`, the connection key and an atomic txid counter. Txids start at 2 and increase strictly.
- `transact` registers a pending entry for the txid, with the expected response type. It sends the request on the schedule, reusing the txid and the attempt count. Each request is authenticated with the connection key.
- The read loop (`Shared::dispatch`) checks, in order: the datagram decodes; the source is the connection's server; `conn_id` matches; `verify_message` passes under the connection key; a pending entry exists for the txid with the expected type. Only the first authentic answer resolves the request. Later copies find no waiter and are ignored. `PONG` answers `PING`.
- If no answer arrives, the pending entry is removed and the result is `Timeout`. The total wait is the sum of the schedule (3.1 s by default).
- `transact` first checks that the connection is still the installed one. If it is not, the result is `Disconnected`, which keeps txids from being reused on an old connection.
- **Serialization.** `Configure`, `Start`, `Stop` and `Restart` take the state lock for the whole exchange, so only one state change is outstanding. The C5's `BUSY` cannot come from concurrent calls on one client. Callers that check state before acting use `lock_state` and `request_locked`. `Ping` and `Status` do not take the lock.
- `RequestResult` maps to `ClientError` in `session.rs::request_error`: `Nack` becomes `ClientError::Nack` (with its reason and text), `Timeout` becomes `Timeout`, `Disconnected` becomes `Disconnected`, and anything unexpected becomes `Protocol`.

### 6.3 Ping and liveness (`supervisor::ping_loop`)

- One loop per connection. Every `ping_interval_ms` it sends one `PING`. It is not retransmitted. It waits up to one interval for the `PONG`.
- A `PONG` resets the miss counter, records the round-trip time, and updates the capture state the UI shows (`on_pong`).
- A timeout adds one to the miss counter. At `offline_after_missed_pings` (3 by default) the loop calls `go_offline`.
- Any other result ends the loop. This covers a closed or replaced connection.

### 6.4 `PONG` reconciliation

`on_pong` compares the device's capture state with what the client follows. It returns a `PongCheck`, which is acted on only when it persists:

| Check | Condition | Action |
| --- | --- | --- |
| `NoEpoch` | The device is `Running` or `Starting`, and the client has no epoch. | `reconcile_restart`: under the state lock, if the state is still `Connected` with no epoch, send `RESTART`. On `EPOCH_STARTED`, record it and start the receiver on it. A running epoch is never adopted, because the decoders need sequence 0 and a frame start. |
| `DeviceStopped` | The device is `Stopped`, and the client follows an epoch. | `reconcile_stopped`: under the state lock, stop the receiver and set `Connected { capture: stopped, epoch: null }`. No message is sent to the C5. |
| `Consistent` | Anything else. | Resets the mismatch counter. |

- **Persistence.** The mismatch counter must reach two in a row. The counter then resets, and the action runs.
- **Races.** While a state change is in flight (`state_change_in_flight`), the check returns `Consistent`, because a `PONG` may predate the change. The check also does nothing unless the state is `Connected` (not `Recovering`).

### 6.5 Disconnect

`disconnect_locked` (called by `disconnect`, `forget` of the active device):

1. If the state is `Connected` or `Recovering`, it sends `DISCONNECT` and waits at most 300 ms (`DISCONNECT_WAIT`) for its `ACK`. The C5 stops capture, ends the connection and broadcasts again at once. `DISCONNECT` is not state-changing, so it takes no state lock: the C5 answers it even while a change is pending, and waiting for that change could use up the whole wait. A retransmission would find the connection gone, so a missing `ACK` is only logged, and the connection counts as ended anyway.
2. `teardown` aborts the ping task, stops the receiver, clears the receiver's peer, and closes the control connection.
3. The device goes into `suppressed` (no automatic reconnect). The active device is cleared. The state becomes `idle_state()`, which is `Discovered` or `Idle` depending on the discovery table.

`Client::shutdown` sends the same `DISCONNECT` (best effort) before it stops the tasks, so closing the app frees the device at once. So does `establish` before it leaves the current connection for a new one, whether to another device or to the same one again: the device left stops capturing and is free at once. Without `DISCONNECT` the C5 would end the connection only after 5 s without a verified packet.

### 6.6 Data encryption

`KnownDevice::encrypt_data` (section 5.3) sets the `ENCRYPT_DATA` flag in the
handshakes with that device. `ClientConfig::encrypt_data` (default `true`, section
3.1) decides only for a device not paired yet. Bit 0 of the accepted response's `data_flags` then says
whether the connection is encrypted. `Connection::is_encrypted()` reports it, and
`SessionView.encrypted` shows it to the UI.

- **Refusal.** With `encrypt_data` on, a connection that comes up plaintext is
  refused with `ClientError::EncryptionNotEnabled`. The client ends it with
  `DISCONNECT`, so the device is free at once, and `DeviceView.encryptionRefused`
  marks a paired device. Automatic reconnection stops until the user connects, so a
  device whose encryption was switched off is not used silently. A refused pairing
  still leaves its session on the device, as a row to revoke.
- **Opting out.** With `encrypt_data` off the flag is not sent, and a plaintext
  connection is accepted. Only the user's choice clears the flag, as the spec asks
  of a downgrade: `connect_without_encryption`, `pair_without_encryption`, or
  turning the policy off. The first two store it only once connected. A plain `pair`
  starts over from `ClientConfig::encrypt_data`.
- **Changing the policy.** `set_encryption_policy` reads the policy, sends a `SET`
  with the `CONFIRM` entry when it lowers it and the user agreed to that, and sends a
  `SAVE` naming `DATA_ENCRYPTION`. Without the user's agreement the device answers
  `DENIED`. If saving fails it sets and saves the old value again, since only the
  answer may have been lost, and reports the failure. Then the flag becomes "policy is not off". A connection that does not fit
  the new policy is replaced at once while capture is stopped; during capture
  `PolicyOutcome.nextConnection` says it waits for the next connection.
- **Decryption.** On an encrypted connection the receiver thread decrypts each
  datagram in place with the connection's data key. This happens after the source
  gate (section 8.1) and before parsing. A datagram that does not decrypt is counted
  as bad, like an invalid record. Records that arrive before the front is ready are
  stored decrypted and replayed (section 7.5).
- **Scope.** Encryption gives confidentiality only. The record CRC does not
  authenticate the content, as the spec says in
  [`DATA_RECORD.md`](../spec/v2/DATA_RECORD.md#encryption). Section 14, item 15,
  applies.

### 6.7 LOG, EVENT and LOG_DATA

The C5 sends `LOG`, `EVENT` and `LOG_DATA` as unsolicited control datagrams and never expects
an answer. The control socket accepts one only if its trailer verifies under the
connection key, it comes from the connection's server, its `conn_id` is the current
one, and its txid is greater than the last one accepted on that connection. Any
other copy is dropped without a reply, so a replayed or reordered message does
nothing.

- **`LOG`.** A line longer than one datagram comes in parts, which
  `stored_logs::LineJoiner` joins before the text is decoded as UTF-8; a line
  with a lost part is shown with `[incomplete]`. Each line goes to `tracing`
  with the target `device`, and to the UI log as `[C5] text` or `[AG32] text`.
  A line that follows dropped lines gets `(N earlier lines dropped)`. The
  levels map as follows: error to `Error`, warning to `Warn`, and info and debug
  to `Info`, because the UI has no debug level.
- **`LOG_DATA`.** After a handshake the C5 pushes the stored logs this PC has
  not confirmed yet: the fault history, the log of a previous boot that died,
  and a flash recording (the HDL repository's `docs/DIAGNOSTIC_LOGS.md`).
  `stored_logs::PushCollector` collects the chunks by area and generation.
  When an area's last chunk arrives, a task reads the lost chunks again with
  `LOG_READ`, saves the area as `<area>-<generation>.bin` (the record stream)
  and `.txt` (one line per record) under
  `state_dir/device-logs/<device id>/`, and, once the area is whole, confirms
  it with `DEVICE_ACTION` `LOG_DELIVERED`, so the C5 stops pushing it. The UI
  log names the saved file. An area cut short by the end of the connection is
  pushed again on the next one. The task stays with the connection that pushed
  the area (`request_ack_on`, `Connection::device_id`): after a switch to
  another device it neither asks that one nor saves into its folder. A chunk
  that arrives after its connection has ended is dropped.
- **`EVENT`.** Every event is traced first. Only events of the current connection
  act, and a late event from an older connection is ignored.
  - `CaptureState` updates the capture view as a `PONG` would. The ping loop then
    reconciles the epoch (section 6.4).
  - `AG32_REBOOTED` and `ENCRYPTION_POLICY` go to the UI log as warnings.
    `AG32_REBOOTED` also makes the client forget the cameras it knew to be
    left out (section 7.6).
  - `CAMERA_RECONNECT` and `CAMERA_FAULT` mark the camera as left out of
    capture, and `CAMERA_RECONNECT` with state 0 takes it back (section 7.6).
  - `UPDATE_PROGRESS` replaces the cached update status
    (`update_status_cached`).
  - `CONNECTION_ENDING` says why the C5 is ending this connection. An unknown
    reason counts as `IDLE`.
    - `TAKEN_OVER`: the state becomes `TakenOver { by: Some(pc_name) }`, the
      device goes into `suppressed`, and the connection is torn down. Nothing
      reconnects by itself, so two PCs do not take the device back and forth.
    - `REPLACED`: the same, with `by: None`; this device's session connected
      from another endpoint (another instance or a copied session).
    - `RESTART`: `Offline`, and the normal automatic connection reconnects
      after the restart (the C5 drops handshakes until then).
    - `REKEY` and `IDLE`: `Offline`, and the attempt timer is cleared so the
      automatic connection tries again at once.

    If the event is lost, the client notices only by missed `PONG`s and goes
    `Offline`; automatic connection then waits while the device is `active`
    (section 7.3).

A lost `LOG` or `EVENT` is not retransmitted. The spec recovers the device state
through `STATUS` and `DEVICE_INFO` instead, and a lost `LOG_DATA` chunk through
`LOG_READ`.

### 6.8 Typed requests

The `Client` methods below wrap the requests of control v2. Each one needs a
connection, and the state-changing ones take the state lock, as capture changes
do. `ClientError::Nack` carries the `NACK` `detail` byte, and its message names
the offending configure entry (`entry N`).

| Method | Request | Result |
| --- | --- | --- |
| `status()` | `STATUS` | `StatusResult`, decoded from the 62-byte result |
| `configure_capture(Configure)` | `CONFIGURE_CAPTURE` | `Configure`, with the values now in effect |
| `configure_device(Configure)` | `CONFIGURE_DEVICE` | `Configure`, with the values now in effect |
| `device_info()` | `DEVICE_INFO` | `DeviceInfo` |
| `device_action(DeviceAction)` | `DEVICE_ACTION` | The result bytes of the action |
| `reboot()` | `DEVICE_ACTION` `REBOOT` | Unit. The connection is marked lost at once. |
| `reboot_ag32()` | `DEVICE_ACTION` `REBOOT_AG32` | Unit. The device answers at once and announces the AG32 with `EVENT` `AG32_REBOOTED` once it is up; requests before that get `INVALID_STATE`. A plaintext connection stays up, with capture stopped. An encrypted one ends after the `ACK` (the new AG32 boot would repeat counter blocks under its data key): the session goes `Offline` and the automatic connection reconnects. |
| `enter_setup()` | `DEVICE_ACTION` `ENTER_SETUP` | Unit |
| `factory_reset()` | `DEVICE_ACTION` `FACTORY_RESET` | Unit. The device forgets this PC's session, so pairing is needed again. |
| `list_sessions()` | `DEVICE_ACTION` `LIST_SESSIONS` | `SessionList` |
| `revoke_session(SessionId)` | `DEVICE_ACTION` `REVOKE_SESSION` | Unit. An all-zero id revokes every other session. |
| `set_encryption_policy(policy, lowering_confirmed)` | `CONFIGURE_DEVICE` `GET`, `SET`, `SAVE`, then a new connection if needed | `PolicyOutcome`. See section 6.6. |
| `connect_without_encryption(device, takeover)`, `pair_without_encryption(device, key, takeover)` | The handshake | Unit. See section 6.6. |
| `update_status()` | `UPDATE_STATUS` | `UpdateStatus`, and it is remembered |
| `update_status_cached()` | none | The last `UpdateStatus` seen, from a reply or an `EVENT` |
| `upload_firmware(image, version)` | `UPDATE_BEGIN`, then the TCP upload | Unit. The image is sent after an accepted `UPDATE_BEGIN`. |
| `cancel_update()` | `UPDATE_BEGIN` with 0 bytes | Unit. A verified image stays and boots at the next restart. |
| `install_firmware(image, identity, cancel, report)` | All of the above, `REBOOT`, a connection and `UPDATE_STATUS` | The final `UpdatePhase`. See [`update.rs`](../crates/client/src/update.rs): it asks for status every 500 ms, connects again whatever `auto_connect` says while the automatic connection holds off, waits up to 120 s for a verdict with its own identity as `target`, and never restarts the device during the self-test. A device still *ready* never restarted and gets `REBOOT` again, which is safe because that state ends with the restart. `Held` means the device keeps a verified image without this update having restarted it. |

The crate-level function `firmware_identity(image)` in
[`firmware.rs`](../crates/client/src/firmware.rs) computes the C5 identity of an
image file. The identity is the one `DEVICE_INFO` reports and the `target` of an
update, so the caller can check that the new image is the one running.

## 7. Session supervisor and state machine

### 7.1 `SessionState` variants

The UI sees these as `state.kind` (section 9):

| Variant | Meaning |
| --- | --- |
| `idle` | No device is discovered or connected. |
| `discovered` | Devices are visible, none is connected. |
| `pairing` | A key handshake is in progress. |
| `connecting` | A session handshake is in progress. |
| `connected { capture, epoch }` | Connected. `epoch` is the epoch being decoded, or `null` while the device is stopped. |
| `recovering { reason }` | The loss monitor asked for a restart. Waiting for the new epoch. |
| `offline` | The device stopped answering. Reconnecting. |
| `takenOver { by }` | The device ended the connection for another holder: another PC took it over (`by` is its unverified name), or this device's session connected from elsewhere (`by` is `null`). No automatic reconnect; `connect` leaves the state. |

### 7.2 Transitions

```text
Idle <--> Discovered        refresh_idle_state: discovery table became empty or non-empty

Idle | Discovered
   |  pair() -> Pairing          connect() / auto-connect -> Connecting
   v
Pairing | Connecting --handshake ok (finish_connect)--> Connected { Stopped, None }
   |   |                                                      |        ^
   |   | failure, not quiet: active = None,                   |        |
   |   |   state = idle_state(); a refusal of a stored        |        | EPOCH_STARTED
   |   |   session may set needs_pairing                      |        | (START, RESTART,
   |   v                                                      |        |  reconcile)
   +-> Idle | Discovered                     sustained loss    v        |
                                             (receiver Notice)  Recovering { reason }
                                                              (no epoch is followed)

PING: 3 missed PONGs, from Connected or Recovering --> Offline (conn dropped, receiver
      stopped, discovery entry forgotten)
Offline --automatic connect succeeds (quiet attempt)--> Connected
disconnect() or forget() of the active device --> idle_state()
CONNECTION_ENDING TAKEN_OVER or REPLACED, from Connected or Recovering --> TakenOver { by }
TakenOver --connect() succeeds--> Connected
```

`Offline` is entered only from a live state. A failed automatic attempt leaves the state `Offline`, because `quiet` is set. `Connected` and `Recovering` both count as connected for `connect`, for `device_views` and for `require_connection`. The stored `generation` counter changes with each new connection, so a task from an old connection cannot change the current state (`set_connected`, `go_offline`).

### 7.3 Automatic connection rules (`supervisor::auto_connect_loop`)

- The loop runs on every `DISCOVERY` and on every reconnect tick (2 s by default). On a tick, while the state is `Idle`, `Discovered` or `Offline`, it also probes the auto-connect devices that need it, at most one probe per device:
  - A device whose own `DISCOVERY` (on the discovery socket, `announced`) arrived within the interval is not probed. It broadcasts, so it serves nobody.
  - A busy device is probed at its address (the latest `DISCOVERY` source, or the registry's `last_addr`). Its answer keeps it listed.
  - A device not heard for two intervals is searched for. Ticks alternate between a unicast probe at its last address and a broadcast `PROBE` to the probe target, which finds it at a new address. Every tick broadcasts when an address is unknown. A device that was connected is in this case right after a disconnect, because a busy C5 sends no `DISCOVERY` and its entry expires.
  - A tick sends either unicast probes or one broadcast, never both, because the C5 answers each source at most once per 100 ms and the broadcast reaches the same devices. Before this rule the second probe of a tick was always dropped.
- A **candidate** is a discovered device that:
  - is in the registry with `auto_connect` set;
  - is not `active` (serving another PC);
  - is not in `needs_pairing` or `suppressed`;
  - has not been tried within the last reconnect interval (`last_attempt`).
- Automatic connection runs only in `Idle`, `Discovered` or `Offline`. It takes `op_lock` with `try_lock`, so a user's `pair` or `connect` that is in flight wins. The attempt is quiet (state stays `Offline`) only when the state is `Offline` and the candidate is the active device.
- **After a takeover.** In `TakenOver` the tick still probes the taken device (auto-connect or not), since the new holder keeps it from broadcasting and only a probe answer keeps it listed for the user's Connect. Automatic connection does not run in `TakenOver`, for any device: the client serves one device, and another connection would replace the notice the user has not acted on. A refused `connect` leaves `TakenOver` for `idle_state()`; the device list then shows the holder (`inUseBy`). Holder names of devices whose `DISCOVERY` or probe answer reports them free are dropped on every pass (`forget_free_holders`), and `forget` drops the device's.
- **No steal-back.** A client that was taken over is in `TakenOver`, where automatic connection does not run, and its device is in `suppressed`. If the `CONNECTION_ENDING` was lost, the client went `Offline` instead; a device that is `active` is never a candidate, so it still waits while another PC holds the device. The test `a_second_client_takes_the_device_over` checks this.
- Taking over is a deliberate `pair` or `connect` from a second client. Its handshake replaces the first connection, and the first connection's teardown sends no `STOP`.

### 7.4 Automatic restart on sustained loss

1. A worker's `StreamPipeline::check` returns a `RestartReason`. The variants are `LossRate`, `ChunkLoss` and `Stall`. The worker stops its pipeline, marks the run as reported, and sends a `Report` with the run's generation.
2. `ReceiverThread::handle_reports` ignores a report whose generation is stale. Otherwise it stops the receiver (records are dropped until the next epoch) and sends `Notice::RestartRequested { epoch, reason }` to `notice_loop`.
3. `notice_loop` calls `recover`. If the state is `Connected` with that same epoch, `recover` increments `restarts`, records the reason as the `Debug` text of the `RestartReason`, and sets `Recovering { reason }`.
4. `recover` retries `RESTART` under the state lock. On `EPOCH_STARTED` it sets `Connected { Running, new epoch }` and starts the receiver on that epoch. Failures are logged and retried after a pause of 250 ms, doubling up to 5 s. The loop ends when the state is no longer `Recovering`, the generation changed, the connection is gone, or the reply is `Disconnected`.

A user's `start`, `stop` or `restart` while recovering is serialized behind the same state lock. It is not rejected (section 14). A successful answer ends the recovery.

#### After a loss of power (`resume.rs`)

Plugging a charger in or out can take the device's power away for a moment. It restarts with capture stopped, and the client reconnects by itself. `Client::resume_capture()` then decides whether capture goes on. A device switched off by hand looks the same to the PC, so the time without power decides:

`time without power = now - last answer before the loss - uptime (DEVICE_INFO)`

The boot, the Wi-Fi and the reconnect are part of the uptime, so a slow reconnect does not count. The result is up to about 2 s too long, because the uptime comes in whole seconds and the device is heard once a second.

Capture starts again when all of this holds:

- The connection was lost while this client followed an epoch or was recovering one.
- The device restarted: its uptime does not reach back to the last answer. A lost connection alone does not count.
- It was without power for at most `resume_max_off_ms`.
- Since then nobody called `stop_capture` or `disconnect`, also while offline, and no other PC held the device.
- Capture went on by itself fewer than 3 times in the last 5 minutes. A supply that cannot carry capture would otherwise restart the device for ever.

A loss is decided about once. Power that goes away again before the decision keeps the wish, and the time counts from the last answer. The client only decides when asked: the app calls `resume_capture` after the profile push (section 11.7), because the device has lost its unsaved settings and refuses requests until its AG32 is up. A restart by `reboot()` during capture follows the same rules. Nothing is stored, so a restart of the app forgets the loss.

### 7.5 The early-record stash

The C5 starts sending records of a new epoch right after it answers `START` or `RESTART`. Those records travel on the data socket, and the `EPOCH_STARTED` reply travels on the control socket. Their arrival order is not guaranteed. The front rejects records of an epoch it has not accepted yet (`PushOutcome::OtherEpoch`), so without a remedy the first records would be lost, and the stream would not start at sequence 0.

`keep_early` therefore stores each `OtherEpoch` record, with its epoch and arrival time. The store holds at most 256 records (the oldest is dropped first). `replay_early` runs on `start_epoch`. It feeds in the records of the new epoch that are at most 1 s old, in arrival order, and drops the rest. The store also fills while the receiver is stopped, so records of old epochs can be present. Replay ignores them.

### 7.6 Cameras the device leaves out

The AG32 leaves a camera out of capture when it failed its bring-up or sends no
data for 500 ms, for example because of a loose cable. It sets the camera up
again by itself: the camera is reconnecting at first, faulted after three failed
attempts (usually `NO_FRAMES`), and tried again every 10 s after that. When it is
back, its stream continues in the same epoch. Until then the stream is silent by
design, so its silence must not trip the stall rule of 7.4. The session keeps
`cameras_out`, a `LeftOutReason` or nothing per camera and connection, and passes which are set to the receiver
(`DataReceiver::set_excluded`), which tells each worker (`WorkerMsg::Exclude`).
`StreamPipeline::check` of an excluded stream returns `None`, whatever its
monitor sees. The flag is not part of an epoch, so a restart keeps it. A frame
that does arrive from an excluded camera is still decoded. Taking the mark off
starts the loss monitor over (`StreamLossMonitor::rearm`), so the silence so far
is no stall. `StatsView` shows
them as `excluded` and `excludedReason` per stream (8.4).

Where they come from:

- `EVENT` `CAMERA_RECONNECT` with state 1 marks its camera as `reconnecting` and
  logs `camera 1 sends no data; the device is reconnecting it`. With state 0 it
  takes the camera back and logs `camera 1 is back`.
- `EVENT` `CAMERA_FAULT` gives the precise reason and logs one `Warn` line, for
  example `camera 1 left out of capture: no frames (fault 5)`.
- The camera bytes of `STATUS` (spec: bit 0 present, bit 1 configured, bit 2
  fault, bit 3 reconnecting, bits 4 to 6 the fault code) replace the set: every
  camera that is faulted or not configured is left out, which is how the AG32
  itself decides, and any other is back. The log lines are the same as for the
  events. Firmware from before the reconnection leaves the fault code 0; the
  reason is then `not found` (no present bit), `faulted` or `not set up`, and
  `faulted` does not replace a precise reason from an event. An all-zero answer
  is ignored: it means the C5 has no AG32 status yet.
- The C5 answers `STATUS` from its last AG32 status, so an answer may predate an
  event. The bytes of a camera are ignored for 1 s after an event about it
  (`CAMERA_EVENT_WINS`).
- The client reads `STATUS` for this when a connection is made, before every
  `START` and `RESTART` (`change_capture` and `reconcile_restart`), before the
  restarts of `recover`, and with every `PING` while a camera is out. So a lost
  `EVENT` is made good within about a second. The public `status()` applies its
  answer the same way. A failed read leaves the earlier knowledge in place.

The log names a camera when it starts reconnecting, when that fails, and when it
is back. The reasons start over with every connection (`reset_stats`) and with
`AG32_REBOOTED`; the next `START` finds the camera again. The UI shows the reason
as a badge on the camera card, with the advice to check the cable where a loose
one can be the cause.

## 8. Data plane

### 8.1 Source filter and framing

- The data socket is non-blocking. A datagram is accepted only if its source IP (in canonical form, so an IPv4-mapped address matches) equals the connected C5's IP. The port is not checked. Other datagrams are counted in `foreign_datagrams` and dropped. `set_peer(None)` (on teardown) drops everything.
- Camera data carries no authentication. The IP check is the only gate, as the receiver's module doc says.
- A datagram that does not parse as a record is counted in `bad_datagrams` and changes no state. The front reports the parse error.
- The buffers of the discovery, control and data sockets hold the largest UDP datagram (`MAX_DATAGRAM_BYTES`). Windows reports a datagram that does not fit as a receive error, and the loops wait a moment after an error, so with a smaller buffer any host on the network could slow the client down.

### 8.2 `ReceiveFront` and `StreamPipeline`

- `ReceiveFront` (in the receiver thread) parses each record and reorders it per camera with the protocol `Sequencer`. It emits `SequencerEvent::Chunk` and `SequencerEvent::Lost`. `event_stream` gives the camera, and the receiver routes the event to that camera's worker.
- `poll` runs every 5 ms while an epoch is set. It releases gaps that have timed out.
- Each worker owns a `StreamPipeline`. `handle` turns an event into `PipelineEvent::Frame`, `FrameDiscarded` (with a reason and an estimated count) or `ChunksLost`. `check` is the loss monitor, which is the restart source. For how the decoder and monitor work, see the [codec notes](codec-crate.md).

### 8.3 `frame_index`

Each worker keeps `next_index`, which starts at 0 for each epoch run:

- every `Frame` event adds one to `next_index` before the frame is offered;
- every `FrameDiscarded` event adds its `frames` estimate.

The index therefore counts decoded and estimated-discarded frames since the epoch started. On a clean stream it is exact: the n-th frame of an epoch has index n. After a loss, the decoder's estimate may be off by a frame or two.

The index does not count frames that were superseded or dropped before the UI. A gap in the indices a UI sees can therefore mean superseded frames, not loss. The loss counters (`chunksLost`, `framesDiscarded`) are the place to look for loss.

### 8.4 Statistics

`StatsView` is built from the receiver snapshot, the rate state and the session.
`recordsPerS` is the change in `released + duplicates + stale` per second, and
`decodeFps` is the change in `framesDecoded` per second. `chunksLost`, `duplicates`
and `stale` come from the sequencer, the frame counters from the pipeline,
`framesForwarded` and `framesSuperseded` from the forwarder (4.4), and the
datagram counts from the receiver. `excluded` and `excludedReason` come from the
session's `cameras_out` entry of the stream (7.6), so the UI can leave a silent
camera out of its mean frame rate and say why. `control` holds `pingRttMs`, `restarts` and
`lastRestartReason`.

**Counters are per connection.** They persist across epochs and automatic
restarts within one connection. They are kept, and still readable, after a
disconnect or an offline period, so the user can inspect the last connection.
They are reset to zero when the next connection to any device is established,
that is, when a handshake is accepted (`Inner::finish_connect`). A failed
handshake changes nothing. The reset covers:

- the receiver: `DataReceiver::reset_stats` makes the receiver thread stop,
  rebuild its `ReceiveFront` (zeroing the sequencer counters), clear the
  early-record stash and zero the datagram, forwarded and superseded counters.
  Each worker rebuilds its `StreamPipeline` (zeroing decoded, discarded and
  window counts) and publishes the zeros before the call returns. Frames still
  waiting for the UI are dropped;
- the rate state, so `recordsPerS` and `decodeFps` start at 0;
- the control counters: `restarts`, `lastRestartReason` and `pingRttMs`.

The receiver is stopped when this happens (`teardown` ran before the handshake),
so no capture counts toward the new connection before its first epoch.
The test `statistics_are_kept_after_disconnect_and_reset_by_the_next_connection`
covers it: capture, disconnect (counters stay), connect (all zero), capture again.

## 9. Events and views

### 9.1 Serde shapes

The serializable types in `events.rs` use camelCase field names. `FrameUpdate` is not serializable; it travels as binary (section 10.4). Two attributes matter:

- `ClientEvent` is **adjacently tagged**: `#[serde(tag = "type", content = "data")]`.
- `SessionState` is **internally tagged** by `kind`, and its struct-variant fields are camelCase (`rename_all_fields`).

`ClientError` serializes to its `Display` string, not to an object.

The configure commands (`get_config`, `read_config`, `set_config`, `save_config`, `set_capture_restarting`) are the exception: they reject with `ConfigError { reason, detail, text }`, so a form can tell a refusal from a failure and mark the entry `detail` names. `reason` is the spec's name, `TIMEOUT` without an answer, or `LOCAL` for a failure that never reached the device.

`DeviceEvent` is `{ kind: "configChanged", domain }` for a change from another connection, or `{ kind: "ag32Rebooted" }`. A device name in a configure reply updates the session, the discovery table and the registry, since a connected C5 does not broadcast.

### 9.2 TypeScript sketch

```ts
// Event payload of "client-event" (ClientEvent, adjacently tagged).
type ClientEvent =
  | { type: "devices"; data: DeviceView[] }
  | { type: "session"; data: SessionView }
  | { type: "stats"; data: StatsView }
  | { type: "device"; data: DeviceEvent }
  | { type: "log"; data: LogLine };

interface DeviceView {
  deviceId: string;            // 16 lower-case hex digits
  name: string;
  addr: string | null;         // "ip:port"
  discovered: boolean;
  active: boolean;             // serving a PC (this one or another)
  paired: boolean;             // stored in devices.json
  connected: boolean;          // this client is connected (Connected or Recovering)
  needsPairing: boolean;
  inUseBy: string | null;      // holder named by an IN_USE refusal (unverified)
  autoConnect: boolean;
  encryptData: boolean;        // this PC requires encryption from the device
  encryptionRefused: boolean;  // it last answered plaintext all the same
  lastSeenUnixMs: number | null;
}

type CaptureView = "stopped" | "starting" | "running" | "stopping" | "fault";

// SessionState: internally tagged by "kind".
type SessionState =
  | { kind: "idle" }
  | { kind: "discovered" }
  | { kind: "pairing" }
  | { kind: "connecting" }
  | { kind: "connected"; capture: CaptureView; epoch: number | null }
  | { kind: "recovering"; reason: string }
  | { kind: "offline" }
  | { kind: "takenOver"; by: string | null };

interface SessionView {
  state: SessionState;
  deviceId: string | null;
  deviceName: string | null;
  encrypted: boolean;   // the current connection carries encrypted records
}

interface StreamStatsView {
  stream: number;              // 0 to 2
  recordsPerS: number;
  chunksLost: number;
  duplicates: number;
  stale: number;
  framesDecoded: number;
  framesDiscarded: number;
  windowDecoded: number;
  windowDiscarded: number;
  decodeFps: number;
  framesForwarded: number;
  framesSuperseded: number;
  excluded: boolean;           // left out of capture (7.6)
  excludedReason: 'reconnecting' | 'absent' | 'notSetUp' | 'faulted' | 'sccbTimeout' | 'muxFailed' | 'verifyFailed' | 'noFrames' | null; // why, while excluded (7.6)
}

interface ControlStatsView {
  pingRttMs: number | null;
  restarts: number;
  lastRestartReason: string | null;   // Debug text, not a stable format
}

interface StatsView {
  streams: StreamStatsView[];  // always three entries
  control: ControlStatsView;
  badDatagrams: number;
  foreignDatagrams: number;
}

interface LogLine {
  tsUnixMs: number;
  level: "info" | "warn" | "error";
  message: string;             // human text, not a stable code
}
```

Notes for M6:

- `epoch`, `addr`, `lastSeenUnixMs`, `pingRttMs` and `lastRestartReason` are always present in the JSON, with `null` for no value. The serde attributes do not skip them.
- `recovering.reason` and `lastRestartReason` contain the `Debug` text of a `RestartReason`. Display them, do not parse them.
- Counters are JSON numbers. They are exact in JavaScript up to 2^53.

## 10. IPC contract (for M6)

This section is the contract the frontend is built against. Tauri 2 converts the Rust argument names from snake_case to camelCase on the JavaScript side, as `commands.rs` documents. Every command rejects with a plain string (section 10.2).

### 10.1 Commands

Every command is registered in `lib.rs` through `tauri::generate_handler!`. The `embedded-sim` feature adds the last three rows.

| Command (`invoke` name) | Arguments (JS) | Returns (TS) | Errors and notes |
| --- | --- | --- | --- |
| `get_build_info` | none | `{ embeddedSim: boolean; version: string; startupError: string \| null }` | Never fails. Works when the client did not start. |
| `list_devices` | none | `DeviceView[]` | Rejects with the startup error if the client is down. |
| `get_session` | none | `SessionView` | As above. |
| `get_stats` | none | `StatsView` | As above. |
| `probe` | none | `void` | Broadcasts a `PROBE`. |
| `pair` | `deviceId: string, key: string, takeover: boolean, allowPlaintext: boolean` | `void` | `allowPlaintext` is the user's choice after a refused plaintext connection, stored for the device. Held by another PC without `takeover`: `device in use by "<name>" (unverified)`. Bad id: `invalid device id "...": expected 16 hexadecimal digits`. Key length outside 16 to 63 bytes: `invalid device key: <n> bytes, expected 16 to 63`. Wrong key: `handshake rejected: BAD_PROOF (...)`. Undiscovered device: `device not found on the network`. |
| `connect` | `deviceId: string, takeover: boolean` | `void` | Not paired: `device is not paired`. Already connected to it: succeeds. Held by another PC without `takeover`: `device in use by "<name>" (unverified)`. |
| `connect_without_encryption` | `deviceId: string, takeover: boolean` | `void` | The user's choice for a device with `encryptionRefused`: connects without asking for encryption, and stores that once connected. Not paired: `device is not paired`. |
| `set_encryption_policy` | `policy: number, loweringConfirmed: boolean` | `{ reconnected: boolean; nextConnection: boolean; reconnectError: string \| null }` | Section 6.6. Not connected: `not connected`. |
| `list_sessions` | none | `{ sessionId: string; idleS: number; current: boolean; pcName: string }[]` | The sessions stored on the connected device, all pages together. `pcName` is the name in the last handshake of the session, empty when not known. |
| `revoke_session` | `sessionId: string \| null` | `void` | Null revokes every session but the current one. The device refuses the current one: `INVALID_PARAM`. |
| `disconnect` | none | `void` | Sends `DISCONNECT`. Succeeds even when nothing is connected. |
| `forget` | `deviceId: string` | `void` | Unknown device: `unknown device`. Disconnects first if it is the active device. |
| `set_auto_connect` | `deviceId: string, enabled: boolean` | `void` | Unknown device: `unknown device`. |
| `start_capture` | none | `number` (epoch) | Not connected: `not connected`. Timeout: `no response from the device`. |
| `stop_capture` | none | `void` | As above. |
| `restart_capture` | none | `number` (epoch) | As above. |
| `get_status` | none | `StatusView` (`crates/client/src/events.rs`; mirrored in `src/lib/api/types.ts`) | The decoded `STATUS` result: capture state, epoch, encryption, per-camera state, Wi-Fi figures, lowest free heap and the counters. A camera is `unknown` while the C5 has no AG32 status yet. |
| `config_param_specs` | none | `{ capture: ConfigParamSpec[]; device: ConfigParamSpec[] }` | The parameter table of `crates/protocol/src/control/params.rs`, which a test holds against `CONFIG_PARAMS.md`. |
| `get_config` | `domain: "capture" \| "device"` | `ConfigItem[]` | Every value of the domain. Capture takes one request per target, since all of them exceed one reply. |
| `read_config` | `domain`, `items: ConfigItem[]` | `ConfigItem[]` | `GET` of the named entries. `RAW_REG` reads the register its value names. |
| `set_config` | `domain`, `items: ConfigItem[]` | `ConfigItem[]` | `SET`: all or none, except `FAILED`. Returns the values in effect. A capture `SET` waits for the connection's profile push, and what the device takes becomes the profile (section 11.7). |
| `save_config` | `domain`, `keys: { param, target }[]` | `void` | `SAVE` of the named values, or the whole domain when empty. |
| `set_capture_restarting` | `items: ConfigItem[]` | `{ values: ConfigItem[] \| null; setError: ConfigError \| null; restartError: ConfigError \| null }` | `SET` of capture values that need capture stopped (`ROI_SCALE`, `TURBO_ENABLE`, `FPS_TARGET`, `FPS_UNLOCK`) or that corrupt frames while it runs (a window move), under the state lock, stopping and restarting running capture even when the `SET` fails. Rejects if the `STOP` fails, and then nothing else was sent. |
| `get_capture_profile` | none | `ProfileView` | The connected device's capture profile: `deviceId`, `sync` (`idle`, `syncing`, `synced`, `failed`), `error`, `deviceCopy` (`unknown`, `same`, `older`), `autoSave`, `saving`. |
| `save_capture_profile` | none | `ProfileView` | Makes sure the device runs the profile, `SAVE`s the capture domain and records that copy. Rejects until a push of this connection has worked. Writes the device's flash. |
| `set_capture_auto_save` | `enabled: boolean` | `ProfileView` | Saves on the device by itself 3 s after changes settle; turning it on saves what the device does not keep yet. |
| `sync_capture_profile` | none | `ProfileView` | Pushes the profile again at once, after a failed push, instead of waiting for the next automatic try. |
| `enter_setup` | none | `void` | Restarts the device into setup mode, which ends the connection. |
| `get_device_info` | none | `DeviceInfoView` | `DEVICE_INFO` with its flags spelled out. |
| `choose_firmware` | none | `FirmwareFile \| null` | Opens the file dialog, then reads and checks the file (ESP image magic, app description, readable version). Null when the dialog was closed. The image stays on this side, so the frontend never holds a path and what was checked is what gets sent. |
| `start_update` | `channel: Channel<UpdatePhase>` | `void` | Starts the update of the chosen file on a task of its own and returns. The channel gets each phase. Rejects when no file is chosen or an update runs. |
| `cancel_update` | none | `void` | Asks the running update to cancel, which works until the device holds a verified image. The final phase says how it went. |
| `get_network_info` | none | `{ discoveryAddr: string; controlAddr: string; dataPort: number }` | Addresses as bound, for example `0.0.0.0:47530`. |
| `get_ui_settings` | none | `UiSettings` (`src-tauri/src/settings.rs`; mirrored in `src/lib/api/types.ts`) | Works when the client did not start. See section 11.8. |
| `set_ui_settings` | `settings: UiSettings` | `UiSettings` | Forces every field into its valid range, saves the file and returns what was stored. |
| `subscribe_frames` | `channel: Channel<ArrayBuffer>` | `void` | Replaces the earlier subscriber. Frame layout in 10.4. |
| `unsubscribe_frames` | none | `void` | Drops the current channel; frames are discarded until the next `subscribe_frames`. Succeeds when nobody is subscribed. |
| `subscribe_landmarks` | `channel: Channel<{ camera: number; points: [number, number][] \| null }[]>` | `void` | Replaces the earlier subscriber. A thread sends the cameras whose landmarks changed, at most every 33 ms, until `unsubscribe_landmarks`, a new subscription or a failed send. See `docs/tracking.md`. |
| `unsubscribe_landmarks` | none | `void` | Ends the landmark thread. Succeeds when nobody is subscribed. |
| `subscribe_preview` | `channel: Channel<{ values: (number \| null)[] }>` | `string[]` (the value names) | The values of the avatar preview, at most 30 times a second, until `unsubscribe_preview`, a new subscription or a failed send. See `docs/calibration.md`. |
| `unsubscribe_preview` | none | `void` | Succeeds when nobody is subscribed. |
| `get_recording_state` | none | `RecordingStateView` | The last recording and replay (running or ended) and the recordings folder. |
| `start_recording` | `name: string; cameras: number[]; maxSeconds: number; sensor: object` | `RecordingStateView` | Records raw frames of the streams to `recordings/<name>.ltrec` in the state folder (letters, digits, `-` and `_` kept; a number added rather than overwrite), for 1 to 600 s. `sensor` goes into the header as it is. Rejects without a camera or a state folder. See `docs/tracking.md`. |
| `stop_recording` | none | `RecordingStateView` | Ends the recording once its file is written out. |
| `start_replay` | `looping: boolean` | `RecordingStateView \| null` | Opens the file dialog on the recordings folder and plays the chosen file to the models and the page in place of the live frames. Null when the dialog was closed. |
| `stop_replay` | none | `RecordingStateView` | Ends the replay; live frames come back. |
| `get_vrcft_module` | none | `{ eyes: boolean \| null }` | Whether VRCFaceTracking's Babble module takes eye data, from its `BabbleConfig.json` under `VRCFaceTracking/CustomLibs` in the roaming data folder. Null without a file that can be read. |
| `enable_vrcft_eyes` | none | `{ eyes: boolean \| null }` | Turns eye data on in that file and keeps its other settings. Rejects when the file isn't there or can't be changed. VRCFaceTracking notices when it starts the next time. See `docs/tracking.md`. |
| `get_vr_status` | none | `VrStatus` | `{ runtime: 'unsupported' \| 'missing' \| 'installed'; hmdPresent; connected; ipdMm: number \| null; test: 'off' \| 'center' \| 'grid'; preview: boolean; error: string \| null; autoConnect: boolean }`. The thread connects by itself whenever SteamVR runs (`autoConnect`); `disconnect_vr` turns that off until the next `connect_vr`. While disconnected it checks SteamVR again without starting it. See `docs/vr.md`. |
| `connect_vr` | none | `VrStatus` | Connects as an overlay app, starting SteamVR if it isn't running. A failure lands in `error`, not a rejection. |
| `disconnect_vr` | none | `VrStatus` | Removes the overlays and lets go of SteamVR. |
| `confirm_calibration_step` | none | `void` | Begins the step the running job waits with; nothing happens when none waits. The headset's trigger does the same. See `docs/calibration.md` 5.3. |
| `start_vr_calibration` | `kind: 'recenter' \| 'preciseRecenter' \| 'auto' \| 'eyelid'`, `text?: VrGuideText` | `void` | Starts a calibration guided in the headset: the gaze's fast or precise recenter or Auto calibrate sequence, or the eyelid job with a dot straight ahead. The job and its show on the VR thread run on one clock. `text` is what `auto` and `eyelid` say before each step, drawn by the frontend. Fails when SteamVR isn't connected, a job runs or the texts don't match the steps. `cancel_calibration_job` also takes the show down. See `docs/vr.md` and `docs/calibration.md` 5.3. |
| `show_vr_check` | `texts: [VrText \| null, VrText \| null]` | `void` | Shows the gaze's last check in the headset for 6 s: the check dots, where each eye landed, and the text of each eye (its median miss). Fails without a check or without SteamVR. |
| `set_vr_preview` | `on: boolean` | `VrStatus` | The VR preview: the 17-dot grid and each eye's live final gaze as dots, until turned off or replaced by a test, a show or a check result. |
| `set_vr_test` | `test: 'off' \| 'center' \| 'grid'` | `VrStatus` | Developer test overlay: nothing, a dot straight ahead, or the 17-dot grid's choreography on the backdrop, looping (see `docs/vr.md`). `ipdMm` follows eye distance changes within a second. |
| `start_embedded_sim` | `key?: string \| null` | `{ key: string; controlAddr: string }` | `embedded-sim` only. Empty or missing key generates one. |
| `stop_embedded_sim` | none | `void` | `embedded-sim` only. |
| `set_sim_faults` | `faults: FaultsArg` | `void` | `embedded-sim` only. Rejects with `the embedded simulator is not running` if none runs. |

`FaultsArg` (camelCase, every field optional, default 0 or `false`):

```ts
interface FaultsArg {
  dropRate?: number;              // record not sent
  duplicateRate?: number;         // record sent twice
  reorderRate?: number;           // record swaps with the next one
  crcCorruptRate?: number;        // bit flip the CRC catches
  bitFlipRate?: number;           // bit flip with a repaired CRC
  dropControlReplyRate?: number;  // control reply not sent
  silent?: boolean;               // ignore all control packets
}
```

The epoch values are `u16`, and JavaScript receives them as numbers.

### 10.2 Errors

Every command returns `Result<T, CommandError>`. `CommandError` is `#[serde(transparent)]`, so `invoke` rejects with a bare string: `ClientError::user_text`, which says the error without protocol names, or the parse message. `config::error_text` logs the `Display` text for developers. The rejection is a `string`, not an `Error` object, so the UI must not read `.message` from it.

### 10.3 The `client-event` event

- Name: `client-event` (constant `CLIENT_EVENT` in `lib.rs`).
- Payload: a `ClientEvent` (section 9), `{ type, data }`.
- Emitted with `app.emit`, so every window receives it. Only the `main` window exists.
- Emitted events are not replayed. An event sent before the page has called `listen` is lost. After a `Lagged` gap in the Rust subscriber, the Tauri layer logs a warning and sends nothing else, so the UI cannot rely on events alone.

**Load sequence (recommendation for M6).** This is a suggestion, not existing code. Call `get_build_info` first, and show `startupError` if it is set. Then call `listen("client-event")`, then `get_session`, `list_devices` and `get_stats`, then `subscribe_frames`. Repeat the three getters after a `Lagged` warning or after a reload.

### 10.4 The frame channel

`subscribe_frames` takes a `Channel<InvokeResponseBody>`, and each message is `InvokeResponseBody::Raw`, which arrives as an `ArrayBuffer`. One message is one frame. Its size is `FRAME_MESSAGE_BYTES` = 12 + 50 176 = **50 188 bytes**.

| Offset | Size | Type | Field |
| --- | --- | --- | --- |
| 0 | 1 | `u8` | `stream`: camera 0 to 2 |
| 1 | 1 | `u8` | reserved, always 0 |
| 2 | 2 | `u16`, little-endian | `epoch` |
| 4 | 8 | `u64`, little-endian | `frame_index` (section 8.3) |
| 12 | 50 176 | `u8[224 x 224]` | pixels, grayscale, row-major |

- **Header size.** `FRAME_HEADER_BYTES` is 12, a multiple of four (`frames.rs` asserts it). The pixel region therefore starts on a 4-byte boundary, and the pixels can be viewed as `new Uint8Array(buffer, 12)`.
- **Reading the header.** The `epoch` and `frame_index` fields are little-endian and not aligned to their size, so read them with a `DataView`, not with typed arrays.
- **Re-subscribing.** A second `subscribe_frames` replaces the first subscriber at once. The old `Channel` is dropped without an error. If a send fails (the webview reloaded or closed), the Tauri layer forgets the channel. The frontend must call `subscribe_frames` again after a reload. `unsubscribe_frames` drops the channel explicitly; the frame thread keeps draining the client's queue.
- **No subscriber.** Frames are dropped, and the thread skips the copy. The frame thread runs from startup, so the client's queue is always drained.
- **Startup failure.** `FrameHub::idle()` is used. `subscribe_frames` still succeeds, and no frames arrive.

### 10.5 Startup failure and `startupError`

`build_state` runs in `setup`. If `Client::start` fails, the error is logged and the state holds `AppState::failed(message)`. The app keeps running. Then:

- `get_build_info` returns `startupError` with the message. It is the one command that works.
- Every other client command rejects with the same message.
- No `client-event` events are emitted, because there is no client.

The message has the form `cannot start the network client: I/O error: discovery: ...`. The usual cause is the discovery port being unavailable. Section 14 has a caveat about how that works on Windows.

### 10.6 Embedded simulator (`embedded-sim` feature)

- Build and run: `pnpm tauri:dev:sim`, which runs `tauri dev --features embedded-sim`. Without the feature, the three `sim` commands are not registered, and `invoke` rejects with an unknown-command error. `get_build_info().embeddedSim` says which build the UI has.
- `start_embedded_sim` requires a running client. It drops any earlier simulator first. It starts `sim::Simulator` with:
  - `control_bind` on `127.0.0.1:0`;
  - `discovery_target` set to the client's discovery address, with an unspecified address changed to loopback (`loopback_target`), so `DISCOVERY` reaches the client without a broadcast;
  - the session store `sim-sessions.json` in the app config directory.
- The simulator's device id is `53494dc500000001` (`sim::DEFAULT_DEVICE_ID`), and its name is `lunatrack-sim`. The UI pairs with the key returned by `start_embedded_sim`.
- The simulator's session store is a separate file. It is not reviewed here. The store of the simulator's own sessions is described in [sim-crate section 6.4](sim-crate.md#64-session-store).

Typical sequence: `start_embedded_sim()` (returns the key), then `pair(id, key)`, then `start_capture()`. Faults are changed with `set_sim_faults`.

### 10.7 npm scripts

Scripts in [`package.json`](../package.json) that matter for M5 and M6:

- `dev` and `build` run `vite dev` and `vite build`. `preview` serves a build.
- `check` runs `svelte-kit sync` and `svelte-check` (`check:watch` watches).
- `tauri` passes arguments to the Tauri CLI.
- `tauri:dev:sim` runs `tauri dev --features embedded-sim`, the desktop app with the embedded simulator.

- `notices` writes the licences that an installer needs (section 11.5).

`tauri.conf.json` runs `pnpm dev` before a dev build, and `pnpm notices` and `pnpm build` before a release build.

## 11. Tauri layer internals

### 11.1 Startup

1. `main.rs` sets the Windows subsystem for release builds and calls `lunatrack_lib::run()`.
2. `run()` calls `init_logging()`. The filter comes from `RUST_LOG`; the default is `info`, plus `debug` for the `client` crate in debug builds (section 11.6). Output goes to stderr with uptime timestamps and targets. A second initialization is ignored.
3. The builder registers `setup`, then the invoke handler. The handler list depends on the feature (section 10.1).
4. `setup` calls `build_state`:
   - `start_client` takes `app.path().app_config_dir()`, creates the directory, and builds `ClientConfig { state_dir, ..ClientConfig::default() }`.
   - `tauri::async_runtime::block_on(start_client)` waits for the start. This is brief, because starting only binds sockets and spawns tasks.
   - On success, `forward_events` subscribes and spawns the event task. `client.take_frame_receiver()` is taken once. `FrameHub::start` spawns the `frame-forwarder` thread. `AppState::build` binds the tracking tap with `client.set_frame_tap` before the client moves into the state. The state is `AppState::new(client, hub)`.
   - On failure, `AppState::failed(message)`.
5. `setup` calls `app.manage(state)`.

### 11.2 State

`AppState` (in `state.rs`) holds:

- `client: Mutex<Option<Arc<Client>>>`. Commands clone the `Arc` through `AppState::client()`. `take_client()` removes it on exit.
- `startup_error: Option<String>`.
- `frames: FrameHub`.
- With `embedded-sim`, `sim: Mutex<Option<sim::SimHandle>>`.

`state::lock` ignores poisoning. The same policy appears in the client's `util::lock`.

### 11.7 Capture profile

The PC owns the capture domain (`profile.rs`). `capture_profiles.json` in the state directory holds, per device id, the values this PC wants (`RAW_REG`, `TEST_PATTERN` and read-only figures excluded), the profile as it last saved it on the device, the crops used with it, and the `autoSave` flag. A missing or corrupt file starts empty.

- **Push.** `profile::watch` follows the client's events. A session that becomes connected to a device, and `AG32_REBOOTED` (the AG32 is back on the device's saved values), start a push: four wildcard `GET`s, then one `SET` per target that differs, globals first. The crop window goes as its triple and `FPS_UNLOCK` with `FPS_TARGET`, in the order the device checks them. Values that need capture stopped, or the window, go through `set_capture_restarting` if capture runs. A value refused with `INVALID_PARAM` or `DENIED` is dropped and the rest sent again; `FAILED`, `INVALID_STATE`, a timeout or a lost connection end the push as `failed`. The profile keeps what this PC wants even where the device runs another value: the device limits a manual exposure to the frame length, and taking the limited value would lose the user's once turbo mode is off. Only refused values and parameters the profile lacks are taken from the device, so a device without a profile gives all its values to a new one. The one exception is `FACE_DEFAULTS` (`config.rs`), the values this app prefers over the factory defaults for the face camera: `ANTI_BANDING` 60. They are sent and join the profile when it has no value for them and the device still runs the factory default (`first_values`). `config_param_specs` gives them as `faceDefault`, which Reset uses. A test pattern left on is switched off.
- **Gate.** A `tokio::sync::RwLock` is held for writing by a push and a save, and for reading by `start_capture`, `restart_capture`, capture `set_config` and `set_capture_restarting`. Capture cannot start before the push, and no change lands in its middle. A `GET` between the push's read and its `SET`s from another connection is not covered; another connection would also raise `CONFIG_CHANGED`.
- **Retries.** A failed push is tried again after 2, 4 and 8 s, then every 15 s, until it works, the device disconnects or another push begins (`push_begun`). The device refuses settings while its AG32 starts, which no event ends on the first start, and for about a minute after a firmware update. The phase stays `failed` during a retry, so the UI does not flicker.
- **Capture after a loss of power.** A push that worked is followed by `Client::resume_capture` (section 7.4), under the gate like any start. The device then runs the profile from the first frame.
- **Changes.** Every capture `SET` reply of this PC goes into the profile while a device is connected, also before the push and after a failed one: the user changed the value, and the next push then sends it instead of undoing it.
- **Saving on the device.** `save_capture_profile` pushes what differs, `SAVE`s the domain and records the profile as the device's copy. While a camera shows its test pattern, it names the profile's values in the `SAVE` instead, so the pattern does not become a boot default. The protocol cannot read the saved profile, so `deviceCopy` is what this PC knows: another PC's save or a factory reset elsewhere are not seen, and the UI therefore offers the save even when the copy counts as the same. With `autoSave` the save follows 3 s after the last change and after a push that left the copy different.
- **Crops.** Once a push has ended, whether it worked or not, and before the UI hears of it, the crops kept for the device replace the current ones (`change_ui_settings`, which leaves a setting the user changes at that moment alone); a device without any takes the current ones. Later crop changes go into the connected device's profile.
- **Event.** `capture-profile` (`PROFILE_EVENT`) carries the `ProfileView` on every change.

### 11.3 Shutdown

`RunEvent::Exit` calls `shutdown(app)`:

1. With `embedded-sim`, the simulator handle is dropped.
2. The client is taken out of the state. `Arc::try_unwrap` runs. If that succeeds, `block_on(client.shutdown())` stops the tasks and joins them. If a command still holds an `Arc`, it is dropped, and `Client`'s `Drop` stops everything when the last reference goes.

The client's `Drop` aborts the tasks and joins the receiver threads, which may block the caller briefly.

### 11.4 Capabilities

[`capabilities/default.json`](../src-tauri/capabilities/default.json) grants the `main` window `core:default`, what the frameless window needs (dragging, minimize, maximize, close, show, focus and the background colours), and `opener:allow-open-url` for a short list of addresses: the release pages of the app, the firmware and LunaTrack-LEAP, the two projects whose models the guides link to, the VRCFaceTracking documentation and its Steam page. Any other address is refused, so a new link in a guide needs an entry here. The plugin's own click handler is turned off in `lib.rs`; the frontend asks for each link (`links.ts`). The dialog plugin is used from Rust only and needs no permission. The download of LunaTrack-LEAP (tracking.md) also runs in Rust and needs none; its address is fixed in the code. The app's own commands are registered through `generate_handler!` and are not listed in the capability file. This review did not check Tauri's default rules for app commands beyond that. `tauri.conf.json` sets `"csp": null`, so no content security policy applies to the M6 page. That is open (section 14).

### 11.5 Bundled files and licences

`build.rs` copies the DLLs that the `tracking` and `vr` crates fetched to `src-tauri/runtime/`, and their licences to `runtime/licenses/`, both git-ignored. `tauri.windows.conf.json` bundles the DLLs by name and the licences as a folder, so an installed app has a `licenses/` folder beside it. The project's own `LICENSE` goes there as well.

`pnpm notices` (`scripts/gen_notices.mjs`) adds `THIRD-PARTY-NOTICES.txt` to that folder: the licences of every crate and JavaScript package that ends up in the app. `pnpm tauri build` runs it first, so it always fits what is built and is not committed. It stops the build on a licence that is not in its list yet, and on a package without a licence text; both want a person to look. A development build has the folder without that file.

### 11.8 UI settings

`ui_settings.json` in the state directory holds what the user can change about the UI, and what the UI wants to remember: pane sizes, crops, the Advanced switches, the tutorial (`tutorial`, `tutorialStep`, `tutorialMarks`), the confirmed version of the safety notice (`safetyNotice`), and whether to check for new versions (`checkUpdates`) and show popups about them (`updatePopup`). The backend stores it and mostly does not interpret it; exceptions are the crops, which the models use, and `saveGazeRuns`.

- **Reading.** Missing fields take their defaults and unknown ones are ignored, so files of older and newer versions load. `normalized()` forces every field into its range.
- **Choices are strings, not enums.** The locale, the palette and the tutorial's state are checked against a list in `normalized()`. With an enum, one value that this version doesn't know would fail the whole file, and every setting would fall back to its default.
- **Ids belong to the UI.** Tutorial steps and calibration items are stored as they come, so renaming one in the frontend loses what was stored for it.

### 11.6 Logging

The client logs with `tracing` and structured fields. Output goes to stderr with
uptime timestamps and targets. Targets are module paths (`client::session`,
`client::packets`, `client::receiver`, ...). Secrets never reach the log: device
key, session key, connection key, proofs, nonces and trailers are not printed, and
ids are shortened (`0102..0708`).

**Default filter** (`init_logging` in `src-tauri/src/lib.rs`): `info` for everything,
plus `debug` for the `client` crate in debug builds (`cfg!(debug_assertions)`).
Release builds default to `info`. `RUST_LOG` overrides it (an unset or invalid value
falls back to the default). The embedded simulator logs to the `sim` target at `info`.

**Changing the level:**

```text
RUST_LOG=client=trace pnpm tauri:dev:sim            # bash
$env:RUST_LOG='client=trace'; pnpm tauri:dev:sim    # PowerShell
RUST_LOG=info,client::packets=debug                 # only the control packets
RUST_LOG=warn                                       # quiet
```

For the `client` tests, set `LUNATRACK_TEST_LOG` (same filter syntax) and add
`-- --nocapture`: `LUNATRACK_TEST_LOG=client=debug cargo test -p client --test capture -- --nocapture`.

| Level | What it shows |
| --- | --- |
| `error` | Unrecoverable failures only (the client could not start). |
| `warn` | Retransmission exhaustion (handshake, requests), unanswered pings (`missed`/`limit`), a NACK to our request, registry write errors, restart failures, a device going offline, an automatic restart request, socket errors. |
| `info` | Lifecycle: client start (bound discovery, control and data addresses) and shutdown; device discovered and expired; pairing started and succeeded (short session id); handshake accepted or rejected (reason); connected, disconnected, back online; capture change requested, `EPOCH_STARTED` (epoch); capture restarted after loss; PONG reconciliation; a device that reports an active PC after it went offline; registry loaded, saved, device forgotten; the first frame of each epoch per stream; a capture summary every `summary_interval_ms` (10 s) per stream (fps, chunks lost, frames discarded over the interval). |
| `debug` | Every control packet in both directions, one line each (`client::packets`): direction `C2S`/`S2C`, peer, txid, attempt, flags, body length and the message summary from the protocol crate. Retransmissions show as `attempt=N`. Dropped datagrams with the reason (decode error, trailer verification failed, wrong `conn_id`, foreign source, unexpected or duplicate txid). Every `DISCOVERY` received and `PROBE` sent. Data plane: sequences declared lost, decoder discards (reason, frames), stale, duplicate and other-epoch records, rejected datagrams (bad CRC, length, ...), foreign data sources, receiver epoch changes and resets. The data-plane lines are limited to one per second per kind, with the number of suppressed lines in `suppressed`. |
| `trace` | One line per accepted data datagram: stream, epoch, seq, outcome. Very frequent. |

Sample at `debug`:

```text
INFO  client::session: pairing started device=5349..0001
DEBUG client::packets: HANDSHAKE mode=key device=5349..0001 data_port=59957 name="test-pc" dir="C2S" peer=127.0.0.1:59956 txid=1 attempt=1 flags=0x00 body_len=58
DEBUG client::packets: HANDSHAKE accepted session=9be7..b1e0 conn=0x1edfcebb dir="S2C" peer=127.0.0.1:59956 txid=1 attempt=1 flags=0x01 body_len=17
INFO  client::session: handshake accepted device=5349..0001 server=127.0.0.1:59956 conn=0x1edfcebb attempt=1
DEBUG client::packets: PONG conn=0x1edfcebb state=Running epoch=1 dir="S2C" peer=127.0.0.1:59956 txid=4 attempt=1 flags=0x01 body_len=7
```

`Inner::log` still sends INFO and above to subscribers as `ClientEvent::Log`, with
levels mapped one to one. `Inner::emit` does the same for lifecycle events that the
caller logs itself with fields. Packets and data-plane lines never reach the UI.

## 12. Windows test-harness note

- `src-tauri/Cargo.toml` sets `test = false` for both the `[lib]` and the `[[bin]]` targets (and `doctest = false` for the lib). Unit-test executables built from them link the webview stack, and on Windows such executables do not start without a Common Controls v6 manifest. The error is `STATUS_ENTRYPOINT_NOT_FOUND`, as `build.rs` notes.
- Application binaries get their manifest from `tauri_build`. Test executables do not.
- `build.rs` covers the test executables: on the MSVC target it emits `cargo:rustc-link-arg-tests=/MANIFEST:EMBED` and `cargo:rustc-link-arg-tests=/MANIFESTINPUT:<path>` for [`windows-tests.manifest`](../src-tauri/windows-tests.manifest). The manifest requests `Microsoft.Windows.Common-Controls` 6.0.0.0. The step reruns when the manifest changes.
- Cargo applies `rustc-link-arg-tests` only to integration tests. That is why the tests live in `src-tauri/tests/`. Unit tests in `src/` would not run on Windows.
- The step runs only for the MSVC target. A GNU target gets no manifest from this file. This was not tested.
- **Rule for future Rust tests in `src-tauri`: put them in `src-tauri/tests/`.**

## 13. Tests

### 13.1 Counts

Counted from the sources (`#[test]` and `#[tokio::test]`).

| File | Tests | What it covers |
| --- | --- | --- |
| `crates/client/src/events.rs` (unit) | 8 | Serde shape of `ClientEvent` and `SessionState` (adjacent and internal tags, camelCase). `ClientError` serializes to its text. `StatusView` follows the spec layout from hand-built bytes and names each camera's state. Camera fault codes map to reasons; a `STATUS` keeps a precise reason and replaces the rest. |
| `crates/client/tests/config.rs` | 7 | The crop scale restarts running capture, also after a refused `SET`, and leaves stopped capture stopped. A plain `SET` of it during capture is refused. A new name reaches the device list. Device notices become events. Forms' `GET` requests read every target. |
| `crates/protocol/tests/config_params.rs` | 3 | The parameter table matches `CONFIG_PARAMS.md`: names, numbers, targets, when, ranges and defaults. |
| `crates/client/src/util.rs` (unit) | 1 | The log throttle lets one line per interval and kind through and counts the rest. |
| `crates/client/src/registry.rs` (unit) | 6 | The encryption flag survives a reload and defaults to required; session ids round-trip. Save and load round trip, no temp file left, damaged file untouched, forget persists, device id hex. |
| `crates/client/src/control.rs` (unit) | 2 | Unsolicited `LOG`/`EVENT` txids must grow; a datagram from a foreign endpoint, another `conn_id` or with a bad trailer is dropped without advancing the counter. |
| `crates/client/src/receiver.rs` (unit) | 6 | Encrypted records decrypt and reach the front; plaintext on an encrypted connection, a wrong key, and an encrypted record on a plaintext connection are rejected and counted; a foreign source is dropped before decryption; early records are kept decrypted and replayed. |
| `crates/client/src/firmware.rs` (unit) | 5 | `firmware_identity` joins the version and the ELF hash prefix, cuts a long version as the C5 does, and refuses short or non-UTF-8 images. `inspect_image` accepts an application image and refuses other files. |
| `crates/client/tests/encryption.rs` | 11 | The policy through the client: Off and raising reconnect and are saved, a fitting connection stays, running capture waits, a plain lowering is denied, a plaintext device is refused until the user chooses, pairing likewise without a takeover, the session list and revoking. |
| `crates/client/tests/update.rs` | 5 | `install_firmware` against the simulator: confirmed, rolled back with its reason, cancelled, reconnected with `auto_connect` off, and refused while capture runs. |
| `crates/client/src/error.rs` (unit) | 1 | A `NACK` with a configure entry index says `entry N`. |
| `crates/client/tests/pairing.rs` | 8 | Discovery lists the simulator. Probe finds a quiet one. Silent devices expire. Pairing stores a derived session, never the key. Wrong key gives `BAD_PROOF` and stores nothing. Short key refused locally. A restarted client resumes with the stored session, and disconnect stops auto-reconnect. Forget removes the entry. |
| `crates/client/tests/liveness.rs` | 12 | A silent device goes offline and reconnects by itself. A second client takes over with `takeover`, and the first ends in `TakenOver` naming it and does not steal it back. A second instance sharing the discovery port and state directory is not taken over by auto-connect, and a manual connect with the shared session reclaims the device (the first instance ends in `TakenOver { by: null }`). Without `takeover` a second PC gets `InUse` naming the holder, and the device list shows it. `disconnect` and `shutdown` free the device within a second, and `disconnect` is not held up by a slow pending `START`. A taken-over client keeps the device listed, is refused naming the new holder, and takes it back with `takeover`. After `REBOOT` (`RESTART` notice) the client goes `Offline` and reconnects. Resting clients send no probe the C5 would drop, and none while the device broadcasts. Simultaneous state changes never meet `BUSY`. Junk datagrams on the control socket are ignored. |
| `crates/client/tests/capture.rs` | 13 | Statistics are kept after a disconnect and reset by the next connection. Frames of all streams equal the reference reconstruction, and stop with capture. Sustained loss causes a restart, and frames resume. Isolated loss does not restart. Foreign datagrams are counted and ignored. A running device without a known epoch gets a restart. A stopped device ends the followed epoch. A camera the device reports out (`CAMERA_FAULT`) or shows faulted in `STATUS` is warned about once and causes no stall restart, and the client forgets it after an AG32 reboot. A camera that comes back delivers frames in the same epoch, also when the event about it was lost. |
| `crates/client/tests/e2e.rs` | 6 | M7 gaps, through a recording relay between client and simulator: replayed genuine replies change nothing, a replayed handshake accept does not hijack a new handshake, wrong-tag replies are ignored, mixed isolated faults cost no restart, a restarted simulator is reconnected with the stored session (capture needs an explicit start), repeated sustained loss restarts at a bounded rate. See [e2e.md](e2e.md). |
| `crates/client/src/resume.rs` (unit) | 6 | The time without power decides, not the time to reconnect. A device that kept running is not interrupted. A loss is decided about once. A stop, an idle device and another device leave nothing to go on with. The fourth loss within five minutes stays stopped. |
| `crates/client/tests/resume.rs` | 5 | The simulator loses its power during capture: after a moment frames of a new epoch arrive; after a longer time, a stop or a disconnect while offline, a lost connection alone, or another PC's use, no `START` is sent. |
| `crates/client/tests/switching.rs` | 4 | Connecting to another device frees the one left at once, and the connected device can be paired again. A pushed log is saved for the device it came from. Oversized datagrams do not slow the client down. |
| `crates/client/tests/soak.rs` | 1 (ignored) | Long run with low isolated faults; run on demand (`SOAK_SECS`). |
| **client total** | **55** (+1 ignored) | |
| `src-tauri/tests/commands.rs` | 5 | Device id validation. Errors serialize as bare strings. Commands answer through a mock app. A failed startup is reported. UI settings saved at the same time all succeed, and the file ends up as the settings in memory. |
| `src-tauri/tests/frames.rs` | 3 | Packed frame layout and offsets. Header size keeps pixels word-aligned. Frames stop after `unsubscribe` and resume after a new `subscribe`. |
| `src-tauri/tests/sim.rs` | 2 | Only with `--features embedded-sim` (`#![cfg(feature = "embedded-sim")]`). Loopback target for an unspecified address. Missing fault fields default to zero. |
| `src-tauri/tests/full_path.rs` | 1 | Only with `--features embedded-sim`. Real commands in user order (embedded sim, pair, subscribe, start) deliver exact frames on the channel, and `client-event` order is devices, connected, stats. |
| **src-tauri total** | **10** (7 without the feature) | |

`crates/client/tests/common/mod.rs` is a helper module with no tests. It starts the simulator and clients on loopback, reserves ports, and waits for conditions.

### 13.2 How to run

```text
cargo test -p client
cargo test -p lunatrack
cargo test -p lunatrack --features embedded-sim
```

- `cargo test -p client` runs the 34 client tests (the soak test is ignored by default). The integration tests use real loopback sockets and the `sim` crate (a dev dependency).
- `cargo test -p lunatrack` runs `commands.rs` and `frames.rs`. `--features embedded-sim` adds `sim.rs`.
- The brief gives about 6 s for the client suite. This review did not run it.

## 14. Known limitations and open items

Each item is checked against the source. Items marked **(spec)** come from the protocol.

1. **GUI not driven by automated tests.** The Svelte frontend (M6) uses these commands and was checked manually; `full_path.rs` drives the commands without a webview (see [e2e.md](e2e.md)).
2. **Plaintext session key on disk.** `devices.json` stores `session_key` in plaintext (section 5.3). The simulator's own session store is a separate file, not reviewed here. Moving the key into the OS keychain is a possible later step.
3. **The device key crosses IPC as a string and is not wiped.** `pair` takes the key as a `String`. The client keeps it in a `Credential::Key` while handshakes retry, and then drops it. Nothing zeroes it.
4. **The holder's name is unverified (spec).** An `IN_USE` refusal is unauthenticated, so `inUseBy` and the error text may be forged; the UI says so. A `TAKEN_OVER` name is authenticated as coming from the C5, but it is still only what the other PC called itself.
5. **A camera's precise fault can be missed with older firmware.** Its `STATUS` has no fault code, which then only comes with `EVENT` `CAMERA_FAULT`; that is best effort and not repeated on a new connection. A client that missed it shows a generic `excludedReason`: `absent` for a camera without the present bit, whatever stopped its probe (also a mux failure or an SCCB timeout), otherwise `faulted` or `notSetUp`.
6. **Some typed requests not exposed.** The configure requests have commands and forms. The firmware update and device information have their commands too. The `Client` also has methods for the other device actions and the `LOG` handling (sections 6.6 to 6.8), which no command or screen uses yet, so a user cannot reboot the C5 from the application.
7. **`BUSY` for recovering is never reported.** `require_connection(true)` is used by every public capture call and by `status`. So the `Busy("capture is restarting")` error is unreachable from the UI. A user's start, stop or restart during recovery waits for the state lock and succeeds. That success ends the recovery, which may be the intended behaviour, but it is not documented.
8. **Restart reasons are `Debug` text.** `recovering.reason` and `lastRestartReason` carry the `Debug` form of `RestartReason`. It is not a stable format.
9. **Port-in-use startup failure on Windows is unverified.** `lib.rs` documents "the discovery port is taken by another instance" as a startup failure. The discovery socket sets `SO_REUSEADDR`. On Windows that option can let a second socket bind the same UDP port, so a second instance might start instead of failing. This was not tested.
10. **No configuration in the UI.** Ports, timers and the state directory are fixed in the Tauri layer (3.3). The `state_dir` default of `.` applies to other embedders that forget to set it.
11. **Lagged events are not resynchronized.** A `Lagged` gap is logged, but the Tauri layer does not resend state. The UI must reload its state itself (10.3).
12. **`frame_index` gaps are ambiguous.** A gap can be superseded frames, not loss (8.3). Only the loss counters tell the two apart.
13. **`frames_forwarded` is not what the webview received.** It counts frames handed to the Tauri layer (4.4).
14. **Frame unsubscribe is best effort.** `unsubscribe_frames` drops the channel; otherwise a subscriber stays until a send fails or a new one replaces it (10.4).
15. **Camera data is unauthenticated.** Only the source IP gates it (8.1). The receiver's own comment says so.
16. **A forged refusal can block automatic connection.** `needs_pairing` is set by an unauthenticated `BAD_PROOF` or `UNKNOWN_SESSION`. Automatic connection then skips the device until a manual `connect` succeeds or the device is forgotten (5.4). The code comment says the refusal is advisory.
17. **Handshake and request latency.** A handshake or request that gets no answer takes 3.1 s to fail (`retransmit_ms` sums to 3100 ms). A `pair` to a device that is not discovered waits `discovery_wait_ms`, 3 s, before `DeviceNotFound`.
18. **Security settings for M6.** `tauri.conf.json` sets `"csp": null`, so the webview has no content security policy (11.4). Review this before the frontend loads anything from outside the app.
