# Real tracking for the LunaTrack PC app

## Context

The PC app still feeds calibration from `calib::SynthSource`, and calibrated values go nowhere except the UI. This plan adds real tracking: decoded camera frames go through user-imported ONNX models, then the existing calibration pipeline, then OSC output for VRCFaceTracking.

Decisions already made by the user:
- **Language and runtime:** Rust with the `ort` crate (ONNX Runtime). CPU and DirectML now; OpenVINO deferred.
- **Models:** the app ships and downloads none. Users import ONNX files and pick the type: Babble face, ETVR LEAP or ETVR NEXT. No training, fine-tuning or data collection. LunaTrack is FOSS/OSHW and not sold.
- **Licence hygiene:** upstream models are non-commercial, so no weights in the repo, tests or CI. Adapters are our own code written from the model contracts, not ports.
- **No plugins, no SHA-256 matching:** three built-in adapters, with a shape check at import.
- **Processor per slot:** eye and face each have their own setting, driven by profiling.
- **Output:** OSC in the format the existing VRCFT Babble module reads.

The 3D-printed parts aren't ready, so real captures aren't possible. Everything here can be built and tested without them. Accuracy work waits for hardware (see Parked).

## Model contracts (verified on the files)

| Type | Slot | Input | Output | One CPU thread (5500X3D) |
|---|---|---|---|---|
| Babble face | Face, stream 2 | `1×1×224×224`, gray 0..1 | 45 values, order known only from upstream's table, no metadata | 17 ms |
| ETVR LEAP | Eye, one run per eye, streams 0 and 1 | `1×1×112×112`, gray 0..1 | 14 values = 7 (x, y) in 0..1: lid distances from points 1–3 and 2–4, pupil at index 6 | 10 ms per eye |
| ETVR NEXT | Eye, one run for both | `1×6×N×N`, N from the file (160, 128, 96, 64), raw 0..255, left RGB then right RGB, gray copied to each channel | 12 values named by metadata `outputs` | 2.3 ms at 160 |

NEXT also needs metadata `preprocess=rgb-raw-0-255` (refuse otherwise) and `expression_range.curves` (piecewise maps for lid, brow and squeeze, identity if absent). A missing eye is an all-black frame. Refuse `temporal_frames` other than 1.

Upstream resizes with bilinear (`cv2.INTER_LINEAR`), so we do too. Area averaging for the smaller NEXT sizes is a Parked comparison.

## Output addresses (verified in the v4.0.0 module DLL)

The module reads the 45 face addresses in Baballonia's table, plus `/LeftEyeX`, `/LeftEyeY`, `/LeftEyeLid`, `/LeftEyeBrow`, `/LeftEyeSquint`, `/LeftEyeWiden` and their right-eye versions. Host and port come from its `BabbleConfig.json` (127.0.0.1:8888). `IsEyeSupported` is false in the shipped config, so the guide has to tell users to enable eye tracking there. T6 confirms this on a real VRCFaceTracking install if available.

## Architecture

```
frame-forwarder ──tap (copy, latest wins)──► tracking::FrameSlots
                                               ├─ tracking-eye thread  (session, adapter)
                                               └─ tracking-face thread (session, adapter)
                                                          │ timed values + active-axis mask
calibration-engine: TrackingSource drains ──► Engine ──► Outputs
                                                           ├─ LiveSnapshot (existing, gains `active`)
                                                           └─ tracking-output thread ──► OSC/UDP
```

- **Two workers:** a 17 ms face run must not delay the eyes. Each owns its session, so a settings change rebuilds only that slot.
- **Inference never runs in `sample()`,** which would block ticks. It only drains results.
- **Tap:** the client calls the tap on its decode threads for every decoded frame, before the UI pacer, so tracking gets full-rate frames (turbo mode runs cameras at 30-60+ fps). `AppState::build` binds it with `Client::set_frame_tap`. The copy goes into a preallocated per-stream buffer only while a slot is active. The tap runs on the decode threads, so it must stay cheap and never block.
- **Staleness is by age:** the tap stamps arrival time, because frames carry no timestamp and no event marks a per-stream stop. Age over 250 ms means that camera is missing. This covers faults, exclusion, recovery and disconnect with no event subscription.
- **Input timing:** results carry their frame's arrival time, converted to the engine clock and kept monotonic per slot. Polling at 120 Hz would otherwise add up to 8 ms of error to a 40 ms cadence, about 20% noise in One Euro's `dt`.
- **Generation counter:** each session has one, and results from an old session are dropped after a model switch.
- **Shutdown:** `TrackingService::shutdown()` joins into the existing `shutdown()` at `lib.rs:156`: stop flag, wake workers, join with a timeout, drop sessions.
- **Panics:** `panic = "abort"` means a worker panic kills the app, so no `unwrap` on the path and no reliance on `catch_unwind`. A native DirectML crash can't be caught; the CPU fallback only covers returned errors.
- **`AppState::failed`:** with an empty `state_dir`, tracking stays off and import is refused.

## Engine changes in `crates/calib`

Omitting an axis isn't enough, because One Euro holds its last value forever and a never-fed slot reads 0.0. Frozen values would feed jobs, L/R blends and snapshots.

- `RawSource` gains a default `drain(t) -> Vec<(f64, RawFrame)>` that wraps `sample`, so `SynthSource` stays unchanged. Each frame comes with its own time. `RawSource::active` gives the mask.
- `Engine::set_active(mask)`, plus `AxisOutput.active`.
- Jobs skip inactive axes. The L/R blend (`engine.rs:359`) uses only the live side when the other is inactive.
- `Engine::reset_item` clears filter state, so a rebuilt filter doesn't replay an old raw value (`engine.rs:218`).
- `LiveSnapshot` carries `active`, so the UI can show "Not provided by this model" and "Camera not available".

## New crate `crates/tracking`

Depends on `ort`, `serde`, `serde_json`, `byteorder`, `calib`. No Tauri and no tokio.

| Module | Contents |
|---|---|
| `axes.rs` | **Axis registry:** the single table of every axis: item, side, axis, domain, face output index or NEXT name, OSC address. A test holds it against the embedded layout, because `engine.ingest` silently ignores unknown keys |
| `runtime.rs` | ORT environment, `Provider { Cpu, DirectMl }`, session builder |
| `frames.rs` | `CameraRole` (0 left eye, 1 right eye, 2 lower face), `FrameSlots`, wait for new frame, age, epoch |
| `preprocess.rs` | Inverse-affine bilinear resample, using the same transform as `render.ts:80-93`: pad colour as luma, rotate clockwise, zoom. Fast path for the plain view |
| `adapter.rs`, `face.rs`, `leap.rs`, `next.rs` | `trait Adapter`: `kind()`, `check_shape()`, `provided()`, `run()`. Non-finite values are dropped here, because NaN sticks in the One Euro state |
| `worker.rs` | Slot thread: wait, preprocess, run, postprocess, publish. Commands: load, unload, reconfigure |
| `stats.rs` | Rolling per-stage timings, input and processed rate, drops, frame age at publish |
| `benchmark.rs` | Timed runs per provider and thread count |
| `store.rs` | Imported models and `tracking.json` |
| `source.rs` | `TrackingSource`: `calib::RawSource` |
| `osc.rs` | Minimal OSC encoder and output thread |

### Adapter behaviour
- **Face:** registry table from output index to axis. Direction pairs combine: `jaw_x = JawRight − JawLeft`, `mouth_x = MouthRight − MouthLeft`.
- **LEAP:** runs each eye in turn. Gaze is the pupil point mapped to −1..1, so existing Auto Calibrate sets centre and range. Lid is the raw distance (about 0..0.4), which is why it needs the lid job. No brow or squeeze, so those are inactive.
- **NEXT:** runs when either eye has a new frame, reusing the other eye's latest frame while it's under the stale limit. A waiting pair would rarely match, since the cameras aren't synchronized. Only a stale eye gets the black frame, and its axes go inactive so the avatar's eye doesn't close. Per-eye gaze goes to each gaze axis.
- **Flip gaze:** `{left, right} × {x, y}`. Upstream notes that `gaze_y_axis` metadata doesn't predict the real sign, mounting isn't final, and calibration can't invert an axis (`params.rs:168` swaps reversed ends).

### Failure handling
A session that fails reports in slot status. GPU failure at load, or repeated run errors such as a removed device, falls back to CPU and says so. Three consecutive CPU errors stop the slot and show the error.

### Import safety
Files are untrusted even when users are trusted:
- Check the 64 MB cap with `metadata` before reading; the largest known model is 23.7 MB.
- `model_check.rs` reads the file and refuses any tensor stored outside it, including in subgraphs. ONNX Runtime alone isn't enough: it looks for such files in the working directory. Crafted fixtures prove it.
- Never register custom operators, so ORT refuses unknown ones.
- Shape check per type, with dynamic batch allowed and N free for NEXT, in `spawn_blocking`.

## Runtime and packaging

T1 settled this. Details and numbers are in `docs/tracking.md`.

- **Crate:** `ort = "=2.0.0-rc.15"`, features `load-dynamic`, `directml`, `std`, `api-24`, pinned exactly because 2.0 isn't stable.
- **Linking:** run-time loading of `onnxruntime.dll` 1.24.4 and `DirectML.dll` 1.15.4, from Microsoft's NuGet packages. The prebuilt static library was tried first and doesn't link on Visual Studio 17.8.
- **Fetching:** `crates/tracking/build.rs` downloads them once to `target/onnxruntime/`, with pinned SHA-256 hashes. `src-tauri/build.rs` copies them for `bundle.resources`. They load by full path from beside the executable, since Windows has its own copies in System32.
- **DirectML rules:** memory pattern off and sequential execution, as ONNX Runtime requires. `error_on_failure`, so a failed registration can't silently run on the CPU.
- **No gate:** two DirectML sessions ran at once with no errors and no gain from a lock.
- **Spinning off:** `allow_spinning=0`, so idle waits don't burn a core during a game.
- **Dev profile:** `[profile.dev.package.tracking] opt-level = 3`, so preprocessing timing is meaningful.
- **Model location:** `app_local_data_dir/models/`, not the Roaming config directory. `tracking.json` stays in `state_dir`.

## Milestones

Work on `feature/real-tracking` in the PC repo only; no firmware change. Stop after each milestone for the user's review. Commit only when asked. Follow the readability style: blank-line blocks, short why-comments, comments on what each test checks.

### T1: Runtime spike (done: run-time loading, no gate)
- Add the crate, `runtime.rs`, fixtures and `cargo run --release -p tracking --example bench -- <model.onnx> [cpu|dml] [threads] [gate]`.
- **Fixtures:** `crates/tracking/tests/fixtures/*.onnx`, tiny graphs of our own from `scripts/gen_test_models.py`, whose outputs are known functions of input pixels. `.gitignore` gets `*.onnx` with an exception for that folder.
- **Prove it under `src-tauri`'s conditions:** `lto = true`, `panic = "abort"`, crate types `staticlib`, `cdylib`, `rlib`, and the Windows test manifest.
- **`DirectML.dll` beside every exe that links it,** including `target/debug/deps` for tests. `copy-dylibs` only covers bin crates on Windows without Developer Mode, so a test helper or build step may be needed.
- **Prove `pnpm tauri build`** gives an installer that runs from another folder and opens a DirectML session.
- **Record numbers** for all models, CPU and DirectML, gate on and off, on the RX 6700 XT in `docs/tracking.md`.
- **Exit:** linking choice recorded, installer size growth reported.

### T2: Axes and calibration foundation (done)
- `axes.rs` registry first, then `default_layout.json`, version still 1:
  - Eye group adds `brow` and `squeeze`, left and right, unit.
  - Keep `jaw_x`, `jaw_z`, `jaw_open`.
  - New groups `mouth`, `cheek`, `nose`, `tongue`. About 30 items, one or two axes each so `AdvancedPane` stays usable, `advanced: true`, URL-safe ids.
  - `messages/en.json` gets the labels, since a missing key silently shows raw text.
- Engine changes above, with tests in `crates/calib/tests`.
- **Source switch:** `Runtime.source` stays `Box<dyn RawSource>`. A `use_tracking` flag in `Inner`, read each loop like `sim_rate_hz`, picks between two owned sources. `spawn()` takes the tracking handle. `runtime(seed)` stays Synth for existing tests. Tracking is the default; Synth is a Developer toggle.
- **UI:**
  - "Simulated input" badge at `[item]/+page.svelte:98` shows the real source.
  - "Not provided" state on items.
  - Collapsible groups in `ItemList`, state in `UiSettings` (`settings.rs`, `settings.ts`, `tests/settings.rs`).
- **Startup warning** through `LayoutInfo.warning` when `calibration_layout.json` lacks registry axes.
- **Update:**
  - `crates/calib/tests/layout.rs:26`
  - `src/lib/state/calibration.test.ts:27`
  - item-id checks in `src-tauri/tests/calibration.rs`
  - `mock/calibration.ts` snapshot
  - `docs/calibration.md`

### T3: Inference core (done)
- `frames`, `preprocess`, `adapter`, three adapters, `worker`, `stats`, `source`.
- Replace `calib::IdleSource`, which stands in for tracking since T2, in the `spawn` call in `lib.rs`.
- `Client::set_frame_tap`, a `TrackingService` in `src-tauri/src/tracking.rs`, created in `AppState::build` and spawned in `setup`, plus shutdown. Seed view transforms from `build()` and update from `AppState::set_ui_settings` (`state.rs:112`).
- **Tests:** preprocessing golden vectors from the formula, channel order and output mapping through fixtures, NaN dropped, generation counter, staleness marks one eye inactive, NEXT black-frame path.
- Optional real-model tests run when `LUNATRACK_MODEL_DIR` is set, and otherwise skip.

### T4: Model store, commands, Settings > Tracking (done; first-run notice and About links wait for the final terms)
- `store.rs` copies imports to the models folder. `tracking.json` holds models (id, type, display name, source file name, size, date), slot choices, per-slot processor and threads, flips, benchmarks and output settings. Same temp-then-rename pattern and `.corrupt` handling as `calibration.json`; `#[serde(default)]` throughout.
- **Commands,** in **both** handler lists in `lib.rs`: `get_tracking_state`, `import_model`, `remove_model`, `select_model`, `set_slot_options`, `get_tracking_stats`. Use the Rust-side dialog as in `choose_firmware` (`commands.rs:434`), so no capability change. Mirror types in `src/lib/api/types.ts` and `commands.ts`, and add mock handlers.
- **UI:** new `tracking` section: entry in `SECTIONS`, and an explicit branch in `settings/[section]/+page.svelte`, because its `{:else}` renders Developer. Update `sections.test.ts:25`.
  - **Eye tracking** and **Face tracking** panels: model select, **Import model…** (type picker, then file dialog), Remove, Processor (Auto, CPU, GPU), CPU threads, Flip gaze per eye, status line with processor, rate and time per frame.
  - Empty state: "No model imported" with a pointer to the guide. Tracking stays off until then.
  - Split the item page's one no-data message into "Not provided by this model" and "Camera not available", and mark items the model does not provide in the list. T2 has one message, because nothing knows the model yet.
  - Developer mode adds per-stage timings and the provider name. Plain wording elsewhere.
- Tile zoom and rotation now change model input, and the UI says so near those controls.

### T5: Calibration jobs and model switching (done)
- `Job::start` requires a centerable axis today (`jobs.rs:135`, `:144-158`), so target selection gets rewritten per job kind.
- **New unit-range job,** with `AutoMethod::Eyelid` and new `AutoMethod::Expression`:
  - **Eyelid:** guided two phases, "keep eyes open" then "close eyes", because blinks are too rare for a percentile to find closed. Range is closed median to open median.
  - **Expression:** "Make this expression a few times". Range p2..p98.
  - **Signed non-centerable axes** (`jaw_x`, `mouth_x`): symmetric range `±max(|p2|, |p98|)`, because `map_simple` divides by `-lo` and a one-sided capture would saturate (`params.rs:174`, `:214`).
  - **Minimum span** per job, since 0.05 may reject raw LEAP lids. Undo stays as it is.
- **Places that hard-code `lookAround`:**
  - `ItemActions.svelte`: `available()`, disabled state, result text
  - `LookAroundOverlay.svelte:7`, `calibration/+layout.svelte:51`
  - `job_kind_of` (`calibration.rs:929`)
  - `validate_item` (`layout.rs:342`)
  - TS `AutoMethod` and `JobKind`, `mock/calibration.ts`
- **Tests:** `src-tauri/tests/calibration.rs:159` and `crates/calib/tests/layout.rs:173` change on purpose.
- **Calibration per model type:** raw LEAP lids and NEXT's lids are on different scales, but `calibration.json` has one range per axis. On a type change, stash the slot's items by type in `tracking.json`, restore that type's stash or defaults, reset filters, and say so in a notice. Switching LEAP and NEXT back and forth then keeps both calibrations.

### T6: OSC output (done; not yet tried with VRCFaceTracking)
- Encoder in `osc.rs`: address, `,f`, big-endian float, via `byteorder`.
- Addresses from the registry. Split axes send both sides every tick (`max(x, 0)`, `max(-x, 0)`), so VRCFT never holds an old value. `squeeze` goes to `/…EyeSquint`; `/…EyeWiden` wasn't sent at first because no model provides it; since `feature/eye-widen` it carries the eyelid's derived widen (`EYE_WIDEN_PLAN.md`).
- `Runtime::tick` publishes `final` values and the mask to a latest-value slot, and `tracking-output` sends, so UDP never adds engine jitter. Only active axes are sent. Sending stops when nothing is active, and resumes on its own.
- **Settings:** on/off (default off), host (default `127.0.0.1`), port (default 8888), prefix.
- **Tests:** a test receiver decodes addresses and values, driven by Synth.

### T7: Profiling and Auto (dropped: not planned)
- `run_tracking_benchmark(slot)`: per usable provider and CPU thread count in 1, 2, 4: session load time, 20 warm-up runs discarded, 200 timed, on the newest real frame or fixed noise. Results: p50, p95, max, and thread CPU time per run, since freeing CPU during a game is the reason to use the GPU. Runs on the slot's worker while inference pauses, with progress. Stored per model and provider.
- **Pace the timed runs like the cameras** (40 ms, or 20 ms for LEAP's two runs). T1 showed DirectML is several times slower paced than back to back, because the GPU drops its clocks between runs.
- **Auto rule, per slot:** CPU if its p95 fits half a frame period (20 ms at 24.6 fps), otherwise GPU if faster, otherwise CPU. First use of a model benchmarks once. The user can rerun during a game, because a GPU under VR load behaves differently from an idle one, and can always choose manually.
- **UI:** a **Measure performance** button and results table per panel.

### T8: Guide and hardening (deferred: no tracking features; merged to main without it)
- `docs/tracking.md`: architecture and profiling numbers.
- User guide `docs/tracking-models.md`:
  - compatible types, exact tested upstream versions, where to download
  - upstream licence terms: non-commercial, no sale with hardware
  - import steps and CPU requirement
  - VRCFT module install, including `IsEyeSupported`
- Third-party notices for ONNX Runtime and DirectML in the bundle.
- Update `plan.md` and `docs/app-backend.md`.
- Soak: 1 hour against the sim with all slots running, watching memory, thread count and rate.

## Reused code
- `calib::RawSource`, `RawFrame::set`, `Engine`, `Outputs`, job framework: `crates/calib/src/{source,engine,jobs}.rs`
- `FrameHub::forward`: `src-tauri/src/frames.rs:98`
- `CalibrationService` patterns: `src-tauri/src/calibration.rs:640`, `:985`, `:1011`
- Latest-wins idea: `FrameSlots`, `crates/client/src/receiver.rs:187`
- `lock()`: `src-tauri/src/state.rs`
- Rust-side dialog: `choose_firmware`, `src-tauri/src/commands.rs:434`
- `ValueSlider`, `Select`, `Tabs`, `Separator` in `$lib/ui`; section pattern in `src/lib/components/settings/`

## Verification

Run for every milestone: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm check`, `pnpm test`, `pnpm build`.

| Milestone | Check |
|---|---|
| T1 | Installer runs from another folder; DirectML session opens on the RX 6700 XT; test exes run; numbers recorded |
| T2 | Registry test passes; all items render; Synth toggle and badge agree; inactive axes skip the blend. User checks the UI |
| T3 | Fixture tests pass; with `LUNATRACK_MODEL_DIR` set, all real models load, run and return in-range values |
| T4 | Import, remove and select work; wrong type, oversize and external-data files refused with clear messages; settings survive restart; `pnpm tauri:dev:sim` with imported models shows slots processing with no UI subscribed; standalone `sim --dead-camera` marks that eye stale without stopping the other. User checks the UI |
| T5 | Jobs and undo work against the sim's Synth input; one-sided `jaw_x` capture doesn't saturate; LEAP/NEXT switch keeps both calibrations. User checks the UI |
| T6 | Test receiver decodes every address; sending stops when stale; loopback with VRCFaceTracking if installed |
| T7 | Table fills for both providers; Auto follows the rule; numbers agree with the `bench` example |
| T8 | Soak flat on memory and threads; guide followed once from a clean state dir |

The sim's frames are synthetic patterns, so these prove plumbing, timing and lifecycle, not accuracy.

## Parked until the 3D prints are ready
- A small frame recorder and replay-to-CSV tool, built when there's hardware to feed it.
- Compare LEAP, NEXT sizes and the face model on real captures, and decide which model the guide recommends first.
- Check gaze signs, left/right camera assignment, and how much the near-lossless codec (NEAR = 3) and 24.6 fps hurt.
- Tune stale time, default filters, percentiles and bilinear vs area resampling against real data.
- End-to-end acceptance in VRChat.

## Licences, Terms of Use and safety notice

User's decisions: a permissive project licence, Terms of Use and a Safety Notice rather than a "EULA", and 3D parts redrawn from measurements. Nothing here is legal advice. This work is separate from T1–T8 except where noted, and doesn't need the 3D prints.

### Positioning
LunaTrack is described as an open DIY design, not a product, in the README, guides, Terms and app text. People build it themselves from the published files, including ordering their own assembled boards. There are no sales, no finished-unit offers and no certification claims.

Publish an assembly guide and a safety page with the LED calculation, modelled on how ETVR documents theirs, in our own words and with our own drive current, duty and eye distance.

Finished boards for the user's 3 friends stay undecided until the National Radio Research Agency answers the KC question.

### Licences
| Repo or part | Licence |
|---|---|
| PC repo | Apache-2.0 (update `"license"` in `package.json`) |
| C5 repo, and AG32 firmware in the hdl repo | Apache-2.0 |
| RTL and PCB files in the hdl repo | CERN-OHL-P-2.0 |
| 3D repo's own parts | CERN-OHL-P-2.0 |

The hdl repo holds both kinds, so its root licence file states which folders use which.

### Audit before publishing
- `src/include/camera/gc0308_default_regs.hpp`: confirm its esp32-camera origin and licence, and keep the required notice.
- `src/camera/gc0308.cpp`: confirm values following the GPL-2.0 Linux driver aren't copied code.
- AG32 SDK and tool-generated files: check what may be redistributed.
- PCB files: the user confirms nothing derives from upstream boards.
- `tests` and `testdata`: the origin of `tdata_eye*.avi` and other captured images; they're git-ignored or need checking before publication.
- `.gitignore` keeps upstream weights out, per T1.

### 3D parts
- Model every part in build123d from the user's own measurements.
- `template/` stays git-ignored and is used only to compare fit, never as imported geometry.
- Record the source of each key dimension in `docs/DESIGN_DECISIONS.md` in the 3D repo.
- Review existing parts, such as `parts/test_bracket.py`, for any template-derived geometry.

### Terms of Use and Safety Notice
`TERMS.md` and `SAFETY.md` in the PC repo, with safety also linked from the other repos. The opening clause: this agreement doesn't replace, override or modify the application's open-source licence, and that licence prevails on any conflict.

Terms cover:
- As is, no warranty, use at your own risk, not a medical device.
- Independence: not affiliated with, endorsed by or supported by Project Babble or EyeTrackVR. Compatibility statements describe technical compatibility only.
- No third-party models included. The user chooses, obtains and imports models, and is responsible for following their licences.
- Privacy: only what the code really does, checked against the code before publishing.

Safety covers IR LEDs near the eyes, stopping on warmth or irritation, and not modifying the LED hardware or the firmware's `LED_DUTY` cap.

- **No compliance claim yet:** the user will redo and record the IEC 62471 and ICNIRP calculation later. Until then no public text says "compliant", and afterwards "calculated against" unless it was tested.

### App changes (added to T4)
- First-run screen with the notices and an "I understand" button, stored in `UiSettings` with the terms version, shown again when that version changes. It restricts no licence rights, and self-built copies may remove it, which is why the files exist too.
- Import dialog notice: the model has its own licence and the user is responsible for following it.
- About section linking the licence, terms, safety notice and third-party notices.

## Out of scope
OpenVINO, CUDA, a separate LunaTrack VRCFT module, native VRChat eye OSC, 3D preview, Korean strings, the "Pause tracking" button.
