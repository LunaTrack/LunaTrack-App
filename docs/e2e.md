# M7 end-to-end verification

## 1. Scope

M7 checks the PC app against the simulator (`crates/sim`) on loopback. The C5 and AG32 hardware is not available yet, so the simulator stands in for the device. Nothing here exercises a real C5, a real AG32 or a real LAN interface. Section 7 lists the checks that a person must run by hand, on a real interface, once hardware or a LAN test is possible.

The tests are in three places:

- `crates/client/tests/`: the client against an in-process simulator (`pairing.rs`, `liveness.rs`, `capture.rs`, `e2e.rs`, plus the ignored `soak.rs`).
- `crates/sim/tests/`: the simulator's own protocol and fault behaviour.
- `src-tauri/tests/`: the Tauri command and frame layer, including `full_path.rs`, which needs `--features embedded-sim`.

At the time of writing, the files on `feature/e2e` that add or change these tests are not yet committed.

## 2. Scenario coverage

Rows marked "plan" map one-to-one to the M7 bullets in `plan.md`. The other rows are the additional M7 checks.

| Scenario | Test file::test name | What is asserted |
| --- | --- | --- |
| Discovery lists the device (plan) | `crates/client/tests/pairing.rs::discovery_lists_the_simulator` | A broadcast DISCOVERY adds the device with its id and name, unpaired and free, and the state becomes `Discovered`. |
| Key handshake pairs and persists (plan) | `crates/client/tests/pairing.rs::pairing_persists_the_session_but_not_the_key` | Pairing connects. `devices.json` holds a 64-character session key that differs from the raw key, and the raw key is not in the file. |
| Session handshake after restart, from the store (plan) | `crates/client/tests/pairing.rs::a_restarted_client_reconnects_with_the_stored_session` | After client and simulator restart, the client reconnects without a key. The `session_id` is unchanged. Disconnect stops auto-reconnect until `connect()`. |
| Wrong key rejected (plan) | `crates/client/tests/pairing.rs::wrong_key_is_rejected_and_nothing_is_stored` | Pairing fails with `BAD_PROOF`. The device stays unpaired and unconnected, and no `devices.json` is written. |
| Forged control packets ignored (plan) | `crates/sim/tests/control.rs::invalid_session_packets_get_no_reply` | A forged trailer, a wrong `conn_id` with a valid tag, a packet from another source endpoint and txid 0 each get no reply. A later valid PING still works. |
| Replayed control packets ignored (plan) | `crates/client/tests/e2e.rs::replayed_genuine_replies_change_nothing` | Genuine PONG, STOP ACK and EPOCH_STARTED datagrams, re-injected while idle and during a START, change no state. The START still times out, and no restart happens. |
| Replayed handshake accept ignored (plan) | `crates/client/tests/e2e.rs::a_replayed_handshake_accept_does_not_hijack_a_new_handshake` | An old authentic HANDSHAKE accept, re-injected during a new handshake, is not used. The new connection id differs, and the new connection answers requests. |
| Junk on the control socket ignored (plan) | `crates/client/tests/liveness.rs::unauthenticated_junk_on_the_control_socket_is_ignored` | Garbage datagrams leave the session connected, with no offline or recovering state and a working `status()`. |
| Wrong HMAC tag rejected | `crates/client/tests/e2e.rs::replies_with_a_wrong_tag_are_ignored_and_the_genuine_one_wins` | A reply with a flipped tag, or a flipped body under the old tag, resolves nothing. The retransmission (at least 45 ms later) completes with the genuine reply. Two damaged PONGs keep the session up. |
| Second PC takes over (plan) | `crates/client/tests/liveness.rs::a_second_client_takes_the_device_over` | The second PC pairs with `takeover`. The first client ends in `TakenOver` naming the second and does not take the device back. The second stays Connected. The simulator accepted two handshakes. |
| Second instance on the same machine takes over | `crates/client/tests/liveness.rs::a_second_instance_on_the_same_machine_can_take_over` | Both clients share the discovery port and state directory. Auto-connect of the second does not take over the busy device. A manual `connect` gets its PROBE answer (not the first instance) and reclaims the shared session without `takeover`; the first instance ends in `TakenOver` with no name (`REPLACED`), and capture works on the second. |
| A held device refuses another PC | `crates/client/tests/liveness.rs::a_held_device_refuses_another_pc_without_takeover` | Without `takeover` the second PC gets `InUse` naming the holder, its device list shows the holder, and the first PC stays connected. |
| Disconnect and shutdown free the device | `crates/client/tests/liveness.rs::disconnect_frees_the_device_at_once`, `shutdown_frees_the_device_at_once` | `DISCONNECT` ends the connection within a second, and another PC then connects without `takeover`. |
| Waiting instances probe sparingly | `crates/client/tests/liveness.rs::waiting_instances_send_only_needed_probes` | Right after a disconnect, while the device may be searched for, nothing is dropped. A resting client sends no probe while the device broadcasts. A second instance watching a busy device sends one unicast probe per interval, the device stays listed, and the simulator drops nothing. |
| Second PC takes over, simulator side | `crates/sim/tests/lifecycle.rs::second_client_takes_over_the_connection` | Capture stops for the first PC, and data goes only to the second PC. |
| Frames decode within NEAR (plan) | `crates/client/tests/capture.rs::frames_of_all_streams_arrive_exactly_and_stop_with_capture` | Every frame of all three streams equals `reconstruct(synthetic_frame(stream, index))`. This is an exact match, which is stricter than the NEAR bound. No frame arrives after STOP. |
| Isolated drop does not restart (plan) | `crates/client/tests/capture.rs::isolated_loss_does_not_restart` | At 1 % drop, the epoch is unchanged, the restart count stays at 0, frames keep arriving (at least 45 more), and chunk losses are counted. |
| Isolated drop, duplicate and reorder together (plan) | `crates/client/tests/e2e.rs::mixed_isolated_faults_cost_no_restart_and_no_wrong_frame` | At 0.3 % drop, 0.5 % duplicate and 0.5 % reorder for 6 s: no restart and the same epoch. Each stream delivers at least 90 frames (about 120 are sent). Every frame is a reference frame within the stream's discard count. The test does not assert "at most one frame lost" directly. |
| Sustained loss causes RESTART and a new epoch (plan) | `crates/client/tests/capture.rs::sustained_loss_restarts_capture_and_frames_resume` | At 60 % drop the client sends RESTART by itself. The restart counter rises with a reason, and the epoch changes. After the loss ends, each stream delivers at least four frames of the new epoch. |
| Sustained loss: bounded restarts, then settles | `crates/client/tests/e2e.rs::repeated_sustained_loss_restarts_at_a_bounded_rate_and_then_settles` | At 60 % drop for 6 s there are 3 to 24 restarts. After the loss ends, clean frames arrive and the loss monitor's window empties of discarded frames (one more restart is allowed until then, because the epoch may have begun under the loss). From there the restart count stays flat for 3 s. |
| Ping silence: Offline, then reconnect (plan) | `crates/client/tests/liveness.rs::a_silent_device_goes_offline_and_comes_back` | A silent simulator makes the session Offline, and `start_capture` then fails with `NotConnected`. When it answers again the client reconnects by itself, and capture works again. |
| Ping silence, simulator side | `crates/sim/tests/lifecycle.rs::silent_mode_ignores_control_and_the_connection_times_out` | In silent mode PINGs go unanswered, and the connection ends by idle timeout. |
| Simulator restart during capture: reconnect with stored session | `crates/client/tests/e2e.rs::a_restarted_simulator_is_reconnected_but_capture_needs_a_start` | After the simulator is shut down the session is Offline. A restart with the same key, id, store and port reconnects with one accepted and no rejected handshake, using the stored session. |
| Short loss of power during capture: capture goes on with the profile | `src-tauri/tests/profile_sync.rs::capture_goes_on_with_the_profile_after_a_short_loss_of_power` | The restarted simulator has lost a setting. The app pushes the profile, then sends one `START`, without a user's request. |
| The client alone starts no capture | `crates/client/tests/e2e.rs::a_restarted_simulator_is_reconnected_but_capture_needs_a_start` | After reconnect the session is `Connected` with no epoch, and the device has epoch 0. The stream stays silent for 1.2 s. A user `start_capture` then gives a new epoch whose frames are exact. |
| Command to frame channel to events, full Tauri path | `src-tauri/tests/full_path.rs::full_user_journey_delivers_exact_frames_and_ordered_events` (`embedded-sim` feature) | Embedded sim starts, the device is listed, pairing and subscription work, and frames match the reference bit for bit. A `devices` event arrives before `connected`, and `stats` arrives after it. |
| `unsubscribe_frames` | `src-tauri/tests/frames.rs::unsubscribe_stops_delivery_and_resubscribe_resumes_it` | After unsubscribe no frame reaches the old channel. A new subscription receives only later frames. |

## 3. Relay test harness

`crates/client/tests/common/relay.rs` sits between the client and the simulator on the control path. Camera data does not pass through it.

- **Discovery redirection.** The client takes device addresses from the source of DISCOVERY. So the simulator is started with `discovery_target` set to the relay's back socket. The relay forwards DISCOVERY from its front socket to the client's discovery port. The client therefore sees the device at the relay's front address, and probes that address.
- **Client to simulator.** Every datagram that arrives at the front socket is sent from the back socket to the simulator. A datagram from any port other than the client's discovery port updates the address that replies go to.
- **Simulator to client.** Every other datagram from the simulator is recorded, byte for byte, before any change. A tamper order can then flip the last byte (the tag, `Tamper::Tag`) or the last body byte, keeping the old tag (`Tamper::Body`). The datagram is then sent to the client's control address. The selector picks which messages are damaged, and a count limits how many.
- **Injection.** `inject` sends any recorded or crafted datagram from the front socket to the client's control socket, as if the device had sent it.
- **Counters.** The relay counts replies damaged (`tampered`) and client datagrams forwarded to the device (`to_sim`).

The relay needed no library change. The client takes its probe target and discovery bind from `ClientConfig`, and the simulator takes its discovery target from `SimConfig`. The relay is only a different address on each side. The branch diff against `main` touches no file under `crates/client/src`, `crates/sim/src`, `crates/protocol` or `crates/codec`.

## 4. Finding: frame_index drift after loss

`frame_index` is the decoder's count of decoded frames plus its estimate of discarded frames, since the epoch began. On a clean stream it is exact. After a discard, the estimate can be off, so the label may lag the true frame number for the rest of the epoch. The pixels are still correct. The drift accumulates within each epoch. The documented estimate is in [app-backend.md section 8.3](app-backend.md#83-frame_index).

How the tests handle it:

- `frame_drift(frame, max)` in `common/mod.rs` looks for the offset `k` in `0..=max` (trying both signs) at which the pixels equal the reference frame at `label + k`. `None` means the frame is corrupt.
- Under faults, `max` is the number of frames discarded on that stream, for example in `e2e.rs::mixed_isolated_faults_cost_no_restart_and_no_wrong_frame`. In `repeated_sustained_loss_...` it is 3.
- The 20 s soak run recorded a largest index lag of 3, and the 600 s run a lag of 35 after about 330 discards per stream (section 5.5). In other words, about one frame in ten discards is not counted, and the error grows over a long epoch.

Consumers must not rely on an exact `frame_index` after a loss. Treat it as an ordering hint only. The loss counters (`chunksLost`, `framesDiscarded`) are the place to look for loss.

**Decision (2026-10-18): won't fix.** The pixels of every delivered frame are correct and current; only the label lags. The cameras are synchronized by hardware closely enough (about ±2 frames is acceptable), and no feature depends on exact frame numbers. A future recording feature should not need `frame_index` either.

## 5. Soak test

`crates/client/tests/soak.rs::soak_with_low_isolated_faults` runs a simulator at 30 fps per camera with low, random, isolated faults, and a client on loopback.

### 5.1 What it does

- **Duration.** `SOAK_SECS` sets the length in seconds. The default is 600, and the minimum is 6 s.
- **Faults.** Drop 0.1 %, duplicate 0.3 %, reorder 0.3 % and CRC corruption 0.1 %. Bit flips are left out on purpose. With a repaired CRC they can yield wrong frames (see [sim-crate.md section 8.1](sim-crate.md#81-bit-flips-can-produce-wrong-frames)).
- **Frame checks.** Every frame is checked on arrival against the reference, as it comes in, so memory does not grow with the run length. The last known label lag for the stream is tried first. If it does not match, the lag is searched up to that stream's discard count.
- **Output.** A line every 10 s with decoded and discarded counts per stream, restarts, frames checked, threads and memory. A summary table at the end.
- **Baseline.** Thread count and working set are read at 5 s, once the thread pools have started.

### 5.2 Assertions

- No restart.
- No corrupt frame delivered.
- Every stream decodes more than 90 % of the expected frames (30 fps times elapsed time).
- At least one fault was applied.
- Threads at the end are at most the baseline plus 2, and the peak is at most the baseline plus 4.
- Working set at the end is at most the baseline plus the larger of half the baseline and 32 MiB.

### 5.3 Metrics source

`crates/client/tests/common/metrics.rs` reads the process metrics. On Windows it uses `windows-sys` (a dev-dependency only, for the Toolhelp thread snapshot and `K32GetProcessMemoryInfo`). Elsewhere it reads `/proc/self/status` (`Threads`, `VmRSS`). If the platform call fails, the metrics are reported as unavailable and the thread and memory assertions are skipped.

### 5.4 Command

```text
cargo test -p client --release --test soak -- --ignored --nocapture
```

With a shorter or longer duration, set `SOAK_SECS` first. In bash: `SOAK_SECS=600 cargo test -p client --release --test soak -- --ignored --nocapture`. In PowerShell: `$env:SOAK_SECS = 600; cargo test -p client --release --test soak -- --ignored --nocapture`.

### 5.5 Results

Summary of the 20 s run (30 fps per stream), reported by the owner:

```
Soak summary (20 s, 30 fps per stream)
stream | expected | decoded | share | discarded | chunks lost | duplicates | stale
     0 |      600 |     594 | 99.0% |         6 |           6 |          0 |    16
     1 |      600 |     591 | 98.5% |         7 |           7 |          0 |    10
     2 |      600 |     583 | 97.1% |        13 |          13 |          0 |    14
restarts 0 | frames checked 1767 | corrupt 0 | largest index lag 3
faults applied: dropped 14 duplicated 40 reordered 52 crc-corrupted 12
threads 16 -> 16 | working set 9140 -> 9264 KiB (+124 KiB)
```

600 s run:

600 s run (release, 2026-10-18), passed in 600.3 s:

```
Soak summary (600 s, 30 fps per stream)
stream | expected | decoded | share | discarded | chunks lost | duplicates | stale
     0 |    18000 |   17615 | 97.9% |       341 |         344 |         12 |   531
     1 |    18000 |   17680 | 98.2% |       282 |         290 |          9 |   452
     2 |    18000 |   17621 | 97.9% |       331 |         335 |          9 |   492
restarts 0 | frames checked 52908 | corrupt 0 | largest index lag 35
faults applied: dropped 507 duplicated 1508 reordered 1496 crc-corrupted 462
threads 16 -> 14 | working set 7100 -> 7584 KiB (+484 KiB)
```

The working-set figure compares the 5 s baseline with the end of the same run. It is not a comparison with the 20 s run. The 10 s samples rise from about 7.1 MiB to about 7.5 MiB during the first five minutes and then hold between 7.48 and 7.62 MiB until the end, with no upward trend. That is allocator and buffer growth to a high-water mark, not a leak. The working set counts the client, the simulator and the test harness together, since all three run in one process.

## 6. Spec drift check

The vendored files in `spec/v2/` are the protocol contract (see [spec/PROVENANCE.md](../spec/PROVENANCE.md)).

- The four files `DATA_RECORD.md`, `golden_vectors.json`, `CONTROL_UDP.md` and `control_golden_vectors.json` have SHA-256 hashes identical to the copies in the HDL repository's `protocol/v2/`. They are also identical to the blobs of HDL commit `83aaab2`, the source commit named in `PROVENANCE.md`. That commit only clarifies in `CONTROL_UDP.md` that the PC sends `PROBE` from a port of its own; the wire format and version are unchanged since `075ffac`.
- In the HDL repository, `npm run test:protocol` (`node tests/proto/test_transport_protocol.js && node tests/proto/test_control_v2.js`) passes. Both suites print `pass`: "transport protocol vectors" and "control v2 vectors". The script lives in HDL; this repository's `package.json` has no protocol test script.

## 7. Manual checklist

Run these by hand. The owner ticks each item.

Commands:

- Embedded simulator: `pnpm tauri:dev:sim` (runs `tauri dev --features embedded-sim`). The key comes from `start_embedded_sim` in the UI.
- External simulator: `cargo run -p sim -- --generate-key --fps 30` prints `generated key: <key>` on stdout. Start the app with `pnpm tauri dev` and pair with that key. For a same-machine test, add `--discovery-target 127.0.0.1:47530`. On a LAN the default discovery target is the broadcast address `255.255.255.255:47530`. Add `--session-store sessions.json` to keep sessions across simulator restarts, and keep the same `--key` between runs.

Checklist:

- [x] Pair with the key shown by the simulator. The device shows as paired and connected.
- [x] Enter a wrong key. The app shows a `BAD_PROOF` error.
- [x] Forget the device, then pair it again.
- [x] Restart the app. It auto-connects to the stored device without asking for the key.
- [x] Start, stop and restart capture with three live cameras. All three deliver frames.
- [x] Set fault fields (drop, duplicate, reorder, CRC). Discards show in the stats. At high rates the app restarts capture, and the epoch number changes.
- [ ] Silent mode: with the embedded simulator, set silent in the dev sim panel. The device shows Offline. Clear silent, and the device returns to Connected. With an external simulator there is no runtime switch: stop the process, then restart it without `--silent` using the same `--key`, `--session-store` and `--control-port`.
- [x] Second instance: with an external simulator and instance A capturing, start `target/debug/lunatrack.exe` as instance B. B lists the device as active and does not take it over by itself. Press Connect in B: B reclaims the shared session without asking, and A shows that its session connected from elsewhere and does not take the device back. Connect in A asks to take over, then takes it back.
- [x] Second PC (M8): with instance B on another state directory or machine, Connect or Pair in B is refused and shows "Used by" with A's name, then asks to take over; confirming takes the device, and A shows "B took over this device". A wrong key on a held device shows `BAD_PROOF`, not the takeover question.
- [x] Disconnect and exit (M8): Disconnect in A, or closing A, frees the device at once; B connects without being asked.
- [x] External simulator on a real LAN interface: discovery works from another machine. Handle the Windows Firewall prompt for the app and for the simulator. The defaults are UDP 47530 (discovery) and 47531 (control).
- [ ] Performance at 30 fps per camera: record backend CPU % and UI frame rate per camera in Task Manager.
- [x] Memory: during 20 minutes of capture, `powershell -NoProfile -File scripts/sample-memory.ps1` (backend and WebView2 private bytes every 30 s) shows a plateau, not a steady climb.

Results of the owner's run on 2026-10-18 and 2026-10-19 (`pnpm tauri:dev:sim` and an external simulator on a second PC over Wi-Fi):

- Pairing, wrong key, forget, auto-connect, capture control and fault fields work. The fault fields are number inputs, not sliders; that is a UI note for M8.
- Takeover by a second instance works after two fixes found by this check: `PROBE` now leaves from a per-instance port (3103666), and resting clients no longer send probes the C5 drops (858a883, 0508674). During a takeover the simulator still drops about 8 packets of the old PC (its remaining PINGs and a RESTART), which was expected without a takeover notice. M8 added the notice (`CONNECTION_ENDING`), so this needs checking again.
- LAN discovery works.
- Memory, 60 minutes at one sample per minute with DevTools closed (`target/mem2.csv`, not committed):

  | Phase | Backend private | Renderer private | GPU private |
  | --- | --- | --- | --- |
  | Warm-up, first 4 min | 6.8 → 8.1 MB | 61 → 118 MB | 167 → 106 MB |
  | Capturing, 18:38 to 19:14 (36 min) | 8.0 to 8.2 MB | 111 to 130 MB, no trend | 105 to 106 MB |
  | Simulator gone (notebook asleep), last 19 min | 8.1 MB | falls to 59 MB | 100 MB |

  No leak. The backend is flat. The renderer swings with JavaScript garbage collection but has no upward trend, and it returns to its idle size once frames stop, so the frame buffers are freed. The JS heap stayed between 16 and 40 MB.

Results of the owner's M8 run on 2026-11-01 (the app against the real C5, with `fv2ctl.py` as the second PC): disconnect, refusal, takeover and taking the device back, a wrong key on a held device, app exit, a second instance and a 10-minute stream at about 280 rec/s all pass. The `RESTART` notice was not part of this run, because the app has no reboot button; the C5 bench and the simulator tests cover it.

## 8. How to run everything

Rust, from the repository root:

```text
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --features embedded-sim -- -D warnings
cargo test --workspace --features embedded-sim
```

Frontend, from the repository root:

```text
pnpm check
pnpm test
pnpm format:check
pnpm build
```

- `pnpm test` runs `vitest run`. The test files are under `src/lib`.
- Without `--features embedded-sim`, `src-tauri/tests/full_path.rs` and `src-tauri/tests/sim.rs` do not compile into the test run.
- The soak test is ignored by default. Run it with the command in section 5.4.
- Protocol vectors: in the HDL repository, `npm run test:protocol` (section 6).
- Simulator and app together: section 7.
