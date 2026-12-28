# LunaTrack — app plan

**Status (2026-12-28):** M0 to M10 are done and merged to main, and so is the PC side of the hdl repo's production firmware plan up to its M8. The board exists and the app has run against it. What came after has [plans of its own](#later-work-with-plans-of-its-own). What is left is under [Open / deferred](#open--deferred). The sections before the milestones record the original pre-hardware plan, corrected where a later milestone changed a decision; the specs in `spec/v2` win over them.

## Context

The PCB hasn't arrived yet, so the PC app (Tauri 2 + Rust + SvelteKit/TS in this repository) has to be built and tested without the AG32 board or the C5. Before building, the PC↔C5 UDP control protocol gets redesigned:

- C5 discovery broadcast
- HANDSHAKE pairing and reconnect, using challenge-response
- persistent session ids
- per-connection keys with an authentication tag on every control packet
- ping/pong liveness
- no CRC

After that comes the PC-side pipeline, running end to end against a simulated C5:

- receive and validate v2 data records
- track epochs and sequences
- decode MED/Rice into three 224×224 grayscale images
- drive capture
- show it all in functional, unstyled Svelte views

UI design was settled in M8.

Decisions so far:

- Protocol and decoder live in the Rust backend.
- A Rust fake-C5 simulator is the test source.
- Challenge-response is the key proof.
- HANDSHAKE covers both pairing and reconnect.
- Only one PC is active per C5.
- Control packets are authenticated, not encrypted. Camera data was plaintext at first; M10 added optional encryption. It stays unauthenticated.

Existing contracts (hdl repo, which remains the protocol authority):

- `protocol/v2/DATA_RECORD.md` + `golden_vectors.json`: 18 B LE header plus a 1400 B payload, with CRC-32/ISO-HDLC. **This is unchanged.**
- `protocol/v1/CONTROL_UDP.md`: v1 control. It stays frozen, and control v2 replaces it.
- `docs/SHARED_IMAGE_CODEC.md` + `logic/sim/verilator/codec_reference.hpp`. The constants are NEAR=3, K=0 and FRAME_SIZE=224:
    - MED predictor, nu3357 non-uniform quantizer (bins |q| = 0, 1, 2 for residual magnitude 0-1, 2-4, 5-9, then floor((|r|+11)/7); offsets 0, 3, 7, then 7|q|-8; max error 3), zigzag mapping
    - Rice K=0 (z zeros and a one) with a 16-bit escape at zigzag ≥ 9
    - frame delimiter `0x0000,0x0001`
    - halfwords are rebuilt from `[lo,hi]` and read from bit 15 down; streams run continuously across records
- Control types (`src/include/transport/transport_types.hpp`): STATUS 02, CONFIGURE 03, START 04, STOP 05, RESTART 06, ACK 80, NACK 81, EPOCH_STARTED 82.

The old v1 PC crate (`git show a2c38ff^:pc/crates/facial-protocol/src/lib.rs` in hdl) has CRC-32 and a continuity tracker worth porting.

## On CRC and security

- **Control v2: drop the CRC.** A UDP datagram is protected by the 802.11 FCS (CRC-32) on each Wi-Fi hop and by the UDP checksum end to end. lwIP generates and checks the UDP checksum by default, and the C5 must leave that enabled. Every control packet after DISCOVERY/PROBE also carries an HMAC tag, which is a stronger check than a CRC. The C5↔AG32 UART hop is a separate link and keeps its own CRC-16.
- **Data record: keep the CRC-32.** It's generated on the AG32, so it is the only check covering the SPI hop into the C5, which the UDP checksum doesn't see. It's also part of the frozen v2 data contract that the HDL repo already implements.
- **Session id is an identifier, not a secret.** It can travel in the clear. The secrets are the device key, the session key and the per-connection key, and none of them ever goes on the air.
- **Control integrity.** After the handshake, every packet in both directions carries a truncated HMAC tag under a fresh per-connection key. A sliding replay window over the transaction id blocks replays. Commands aren't secret, so they aren't encrypted. The cost on the C5 is one hardware SHA-256 over less than 128 B per packet, at a few packets per second.
- **Camera data** stays unauthenticated. The PC accepts records only from the paired C5's IP. CRC-32 catches corruption but not forgery. M10 added AES-128-CTR encryption, which gives confidentiality only; the client asks for it by default.

## Control protocol v2 (summary; full spec in hdl `protocol/v2/CONTROL_UDP.md`)

- **Datagram** = 12 B header (magic `0xC543`, version 2, type, flags, attempt, u32 txid, u16 body length) ‖ body ‖ 16 B auth trailer.
    - DISCOVERY and PROBE have no trailer.
    - Flags: bit0 RESPONSE, bit1 NACK, bit2 MODE (HANDSHAKE requests only).
- **Types:**
    - `0x20 DISCOVERY` (C5→PC): device_id, c5_nonce, name.
    - `0x23 PROBE` (PC→C5): asks for a unicast DISCOVERY.
    - `0x21 HANDSHAKE` request (PC→C5, key or session mode): device_id, c5_nonce, pc_nonce, session_id, data_port, pc_name.
    - `0x21 HANDSHAKE` response (C5→PC): accepted, reason code, session_id, conn_id, reason text.
    - `0x22 PING` / PONG.
    - STATUS 02, CONFIGURE 03, START 04, STOP 05, RESTART 06.
    - ACK 80, NACK 81, EPOCH_STARTED 82.
    - Types 02–06 and 80–82 keep their UART values. HELLO is dropped.
- **Keys:**
    - `session_key = HMAC-SHA256(key, "FV2SK" ‖ device_id ‖ session_id)`.
    - `conn_key = HMAC-SHA256(session_key, "FV2CK" ‖ c5_nonce ‖ pc_nonce)`.
    - The PC stores `session_id` + `session_key`, never the key.
- **Trailers:**
    - HANDSHAKE request: `HMAC(credential, "FV2HS" ‖ header ‖ body)[:16]`, where the credential is the key in key mode or `session_key` in session mode.
    - Everything else: `HMAC(conn_key, "FV2MS" ‖ header ‖ body)[:16]`.
    - A rejected HANDSHAKE has a zero trailer. It is unauthenticated, so the PC treats it as advisory and never deletes a stored session because of one.
- **Replay:**
    - txid starts at 1 per connection and is strictly increasing.
    - The C5 keeps a 64-wide sliding window: a retransmit of a seen txid replays the cached response (10 s), and anything older than the window is dropped.
    - The C5 accepts a nonce only if it is one of its last 3, and only once.
- **Flow:**
    - The C5 broadcasts DISCOVERY every 1 s to PC port 47530 while it has no active PC, and answers PROBE on its control port 47531 at any time.
    - A valid handshake took over from the previous PC at first (latest wins). Since the connection lifecycle amendment, a held device refuses another PC with `IN_USE` unless it sets the `TAKEOVER` flag.
    - The PC pings every 1 s and marks the C5 offline after 3 missed PONGs. It reconnects via PROBE, then a session handshake.
    - The C5 ends the connection after 5 s without a valid packet, on takeover, or on `DISCONNECT`. It then issues STOP_CAPTURE and resumes broadcasting.
    - Data goes to `pc_ip:data_port`.
- **Key requirement:** the key-mode proof allows offline guessing by anyone who sniffs it, so C5 keys must be high-entropy, device-generated secrets (≥ 128 bits).

## Repository layout (target)

```
lunatrack/
  Cargo.toml          # [workspace]: src-tauri, crates/*
  spec/               # vendored hdl protocol docs + golden vectors (v2 data, v2 control) + PROVENANCE.md (hdl commit)
  crates/
    protocol/         # pure: v2 data record, v2 control codec, CRC-32, key derivation + tags, replay window, continuity tracker
    codec/            # pure: streaming decoder + reference encoder
    sim/              # fake C5: lib + `sim` bin (discovery, probe, handshake/session store, ping, capture, data, faults)
  src-tauri/          # app: discovery, device registry, control client, receiver, session, settings, IPC
  src/lib/            # TS: typed API, runes state, canvas rendering, functional views
```

## Milestones

Each milestone gets its own `feature/` branch, merged with `--no-ff`. M1 is on hdl.

**M0: PC repo baseline (on `main`)**

- Add a root Cargo workspace (`members = ["src-tauri"]`, later `crates/*`) and move `Cargo.lock` to the root.
- Add `/target/` to the root `.gitignore`. `src-tauri/.gitignore` already covers `src-tauri/target/` and `gen/schemas`.
- Make the initial commit: scaffold, `AGENTS.md` and this plan.

**M1: Control v2 spec (hdl `feature/control-udp-v2`)**

- Write `protocol/v2/CONTROL_UDP.md` as summarized above.
- Add `protocol/v2/control_golden_vectors.json` with fixed key/nonces covering:
    - derived keys
    - DISCOVERY and PROBE
    - key-mode HANDSHAKE request, accept and reject
    - session-mode HANDSHAKE and accept
    - PING/PONG
    - START/EPOCH_STARTED
    - CONFIGURE/NACK
- Extend `tests/proto/test_transport_protocol.js`. It independently rebuilds every vector from its fields, checks the tags, and rejects tampered or replayed packets.
- Update `protocol/README.md` so control is v2 and v1 is frozen. Note the C5 migration as pending.

**M2: `protocol` crate**

- Data record parse/build with typed errors.
- Control v2 encode/decode, one Rust type per message direction.
- `hmac`/`sha2` key derivation, handshake proof and message tags.
- Replay window.
- `StreamContinuity`, covering gaps, duplicates, reorders and wrap (replaced by `Sequencer` in M3).
- Tests: all golden vectors, CRC check value `0xCBF43926`, and negative cases (bad tag, wrong key, replayed txid, stale nonce).

**M3: loss-tolerant receive pipeline (`codec` crate + `protocol` rework)**

Policy: a single missing, duplicated or reordered record only drops the affected frame. `RESTART_CAPTURE` is reserved for sustained loss.

- **`protocol`: `Sequencer`** replaces `StreamContinuity`. It holds a per-stream reorder buffer for the accepted epoch and releases chunks in sequence order. It drops duplicates and stale records. A missing sequence is declared lost after 8 newer records or 20 ms (configurable), and the reorder buffer advances past it.
- **`codec`: `StreamDecoder`** for each camera.
    - It decodes MED/Rice bit by bit across chunks into 224×224 frames.
    - A loss, or a malformed frame (wrong pixel count before the delimiter, invalid code), discards the current frame.
    - After a discard, it hunts for the next delimiter. The delimiter is not byte-aligned: it is a run of ≥ 31 zero bits followed by a 1. The longest natural zero run is about 17 bits, so the pattern is unique.
    - At epoch start it is synced at a frame start.
- **`codec`: `StreamEncoder`** is ported from `codec_reference.hpp`. The simulator and the tests use it.
- **`codec`: `LossMonitor`** is pure, with time injected. Per stream it counts decoded and discarded frames over a 2 s window. It requests a restart if discards exceed 30%, or if no frame decodes for 1 s while RUNNING. All values are configurable.
- **`codec`: `ReceivePipeline`** is the glue: sequencer → decoders → frames + monitor. The app only wires sockets and timers to it.
- Tests:
    - round-trip with |err| ≤ NEAR
    - chunk-boundary splits at every offset
    - multi-frame streams
    - the delimiter-uniqueness property under random and escape-heavy content
    - re-sync after a loss at every chunk position
    - reorder, duplicate and loss detection
    - the restart policy (rate and stall)
    - optionally, a fixture from the hdl C++ reference model

**M4: `sim` crate (fake C5)**

- Does the DISCOVERY broadcast and answers PROBE. Holds a key and a session store (JSON file under the OS temp or a given dir).
- Handles handshake accept/reject and takeover, connection keys and tag checks, the replay window, and the response cache.
- Handles PING/PONG, STATUS/START/STOP/RESTART/CONFIGURE (NACK), and STOP on connection end.
- Streams synthetic frames for 3 cameras at a configurable fps to the PC's `data_port`.
- Fault injection: drop, dup, reorder, CRC corruption, payload bit-flip, dropped control replies, ping silence (going offline), forged/replayed control packets.
- Runs as a CLI: `cargo run -p sim -- --key <key> --fps 30`.

**M5: App backend (`src-tauri`)**

- **Discovery listener, PROBE sender and device registry:** known devices with `session_id` + `session_key`, persisted in the app config dir.
- **Control client:** connection key, tags, txid counter, retransmit, one state-changing request outstanding.
- **Ping monitor:** Online/Offline, auto-reconnect.
- **Receiver:** accepts only the paired C5's IP and feeds `ReceivePipeline`. When the loss monitor asks for a restart, it sends RESTART and drops data until EPOCH_STARTED.
- **Session state machine:** Discovered → Pairing → Connected → Running(epoch) → Recovering → Offline.
- **Stats.**
- **IPC:**
    - commands: `list_devices`, `pair(device, key)`, `forget`, `connect`, `start`, `stop`, `restart`, `status`, settings
    - device/session/stats events, throttled to about 10 Hz
    - frames as raw bytes over a `tauri::ipc::Channel`, latest frame wins
- **Dev-only "embedded simulator" command**, so `pnpm tauri dev` works with no external process.

**M6: Functional frontend (unstyled)**

- `src/lib/api` holds typed wrappers that mirror the serde types.
- `src/lib/state/*.svelte.ts` uses runes.
- Views:
    - a device list with a pair dialog (key prompt) and forget
    - online indicator
    - start/stop/restart
    - three `CameraView` canvases
    - stats and log

**M7: End-to-end verification**

Status: done, merged as 064470c; see docs/e2e.md. Silent mode and CPU % left unchecked by choice.

- An integration test that runs the sim plus the backend core on loopback:
    - discovery, then a key handshake, then a session handshake after a restart (persisted)
    - a wrong key is rejected
    - forged and replayed control packets are ignored
    - a second PC takes over
    - frames decode within NEAR
    - an isolated drop, duplicate or reorder loses at most one frame and does not restart
    - sustained loss leads to RESTART and a new epoch
    - ping silence shows the device Offline, then it reconnects
- Manual run with `pnpm tauri dev` against the embedded or external sim.

**M8: UI shell (LunaTrack)**

Status: done on `feature/ui-shell`, checked by hand in the Tauri window against the simulator over three review rounds; see docs/design.md and docs/frontend.md.

- Design system: moonlit tokens from the logo, Gmarket Sans titles, Pretendard body, rem scale driven by a font-size setting, dark only.
- Frameless window with our own title bar, status pill and floating dock; startup splash only when startup takes over 300 ms.
- Devices (cards, details, pair, re-pair, forget, takeover notes), Tracking (three cameras, capture panel), Settings (appearance, connection, developer with fault presets), Calibration placeholder.
- Paraglide i18n (English; Korean deferred), UI settings persisted by the backend, dev-only mock backend for browser review.

**M9: Calibration**

Status: implemented on `feature/calibration` and merged to main. The full description is in docs/calibration.md.

- **Pipeline per axis:** raw (input rate) → filter (engine rate, default 60 fps) → minus center → map → L/R sync blend → clamp (last, so nothing leaves the bounds).
  - Mapping has two modes. Simple maps an ease range, and keeps signed axes piecewise so 0 stays 0. Graph fit uses a monotone cubic curve (Fritsch–Carlson).
  - Rust does every calculation. The graph editor draws curves sampled by Rust.
- **Filters:**
  - Modes: Inherit, None, Smooth (One Euro) and Predict (One Euro plus a lead).
  - A strength macro sits over the real parameters, which can be edited under an inline "Fine tune".
  - The filters are modular: a trait plus parameter specs, so the Fine tune UI is generated from them.
- **New crate `crates/calib` (pure):**
  - a layout JSON (groups, items, sides, axes, actions, i18n keys), embedded and overridable by `calibration_layout.json` in the state dir
  - parameters in `calibration.json`, with unknown entries kept
  - the engine, jobs and a synthetic source
- **Gaze actions:**
  - Recenter uses a button countdown (default 5 s).
  - Auto Calibrate shows a full-window "Look around" overlay (default 20 s). It sets the center and a p2..p98 range, and can be undone.
  - Eyelid shows a disabled Auto Calibrate button.
- **Live values:**
  - The values of the watched item are pushed over a Channel to the range bars (grey filtered, white final, gold handles) and the gaze canvases (grey centered, white final).
  - A synthetic tracker produces input at 30 Hz, adjustable in Developer, where the engine tick time is also shown.
- **Settings:** a Calibration section holds the engine rate, the filter defaults and the gaze action durations.
- **Deferred:**
  - eyelid auto-calibration (guided close/open plus passive blink capture, with sound cues)
  - more filters (Kalman, moving average)
  - multithreading the engine, until it is measured
  - real ML tracker input
  - an OpenVR guide app
  - the preview and its popup, output to other programs, and profiles

**M10: Control v2 amendment (`feature/control-v2-amendment`)**

Status: implemented and bench-checked against the C5 on 2026-10-27 (encrypted streaming, `LOG` lines, reconnects). This is milestone M6 of the hdl repo's production firmware plan: the C5 firmware speaks control v2 as amended on 2026-10-25, and the PC crates follow it.

- Re-vendor `spec/v2` (with `CONFIG_PARAMS.md`) from the hdl repo.
- **`protocol`:** 256-byte bodies; typed `CONFIGURE_CAPTURE`/`CONFIGURE_DEVICE`, `DEVICE_INFO`, `DEVICE_ACTION`, `UPDATE_BEGIN`, `UPDATE_STATUS`, `LOG` and `EVENT`; `STATUS` result; `NACK` `detail`; reason codes 9–12; the `ENCRYPT_DATA` handshake flag and `data_flags`; `DataKey` and AES-128-CTR record encryption; device keys of 16–63 bytes.
- **`sim`:** the C5 side of all of it: encryption policy, a parameter model with the C5's rounding, device info and actions, sessions, a TCP firmware update with a simulated self-test, `LOG` and `EVENT`.
- **`client`:** asks for encryption by default and decrypts records; accepts `LOG` and `EVENT`; typed `status`, configure, device info and actions, and the firmware upload.
- Not in this milestone: UI for device settings, camera tuning, device info and firmware update.

**Later work under the hdl production firmware plan**

Status: done and merged to main. These have no milestone number of their own in this plan.

- **Diagnostic logs (hdl M7):** the protocol crate and client join `LOG` parts of up to 512 bytes and receive and save the stored log areas.
- **Camera exclusion (hdl M7):** a camera the C5 reports as absent or faulted is left out of the loss monitor, so a dead camera no longer restarts the epoch.
- **`nu3357` quantizer (2026-10-31):** the `codec` crate follows the new quantizer with Rice K=0. Banding was accepted on the bench.
- **Connection lifecycle (hdl M8):** `DISCONNECT`, `IN_USE`, the `TAKEOVER` flag and `EVENT` `CONNECTION_ENDING` in the protocol crate, client, simulator and UI (take-over confirmation, "taken over by" notice).
- **Named `SAVE` (hdl M9):** `SAVE` entries name a target or single parameters, and the other saved values stay. The protocol crate's vectors and the simulator follow it; the UI uses it from U2. `Client::configure_capture` and `configure_device` already carry the entries.
- **Device configuration (U2):** every parameter of `CONFIG_PARAMS.md` except `DATA_ENCRYPTION` has a control: per-camera settings and framing popups, a global capture popup and Settings > Device, with a developer mode that hides the low-level parts. The parameter table moved to the protocol crate, and a test holds it against the spec.
- **Session administration (U4):** the encryption policy on Settings > Device, with what the PC requires stored per device and **Connect without encryption** as the deliberate way down; the sessions stored on the device, with revoking, in a popup on the device page.
- **Firmware update (U3):** device information and the whole update on Settings > Update: file check, transfer, restart, reconnect and the self-test's verdict, in `Client::install_firmware`.

## Later work with plans of its own

- **Real tracking:** imported models, calibration of real input, output to VRCFaceTracking and guided calibration in the headset, in [docs/real-tracking/](docs/real-tracking/PLAN.md) with a plan per part beside it.
- **Workbench redesign** of the pages and the shell: [docs/redesign/](docs/redesign/PLAN.md).
- **Calibration preview** on a 3D avatar: [docs/preview/](docs/preview/PLAN.md).
- **Onboarding:** the first run with the safety notice, the tutorial, the guides, the licences and the README, in [docs/onboarding/](docs/onboarding/PLAN.md).

## Verification commands

- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`
- `pnpm check`
- `npm run test:protocol` in hdl, for the vectors
- `cargo run -p sim -- …` + `pnpm tauri dev`

## Open / deferred

- The encryption policy control once stayed disabled across reconnects until the app restarted, with no error or panic in the terminal, and it could not be reproduced. Its row now says what holds it, so the next occurrence names the cause.
- A deband or dither filter on decoded frames, only if banding is found to hurt tracking.
- Camera data authentication: the amended v2 encrypts records (confidentiality only); authenticity would need a new record format.
- UI: tracking pause, and a bundle-identifier change (needs a migration of the app-data directory).
