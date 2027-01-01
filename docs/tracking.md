# Tracking runtime

How the app runs tracking models, and what they cost. The plan is in
[real-tracking/PLAN.md](real-tracking/PLAN.md).

## Linking

The app loads ONNX Runtime at run time (`ort` with `load-dynamic`), from two DLLs
beside the executable.

| File | Package | Version |
|---|---|---|
| `onnxruntime.dll` | `Microsoft.ML.OnnxRuntime.DirectML` | 1.24.4 |
| `DirectML.dll` | `Microsoft.AI.DirectML` | 1.15.4 |

- **Why not static:** `ort`'s prebuilt static library (ONNX Runtime 1.31) doesn't link
  on Visual Studio 17.8, because it needs `__std_*` functions from a newer MSVC STL. It
  would tie every builder to a recent Visual Studio, and it's a 360 MB library to link.
- **Why 1.24.4:** it's the newest DirectML package. `ort` is built with `api-24` to match.
- **Fetching:** `crates/tracking/build.rs` downloads both packages from NuGet once, checks
  their pinned SHA-256 hashes, and keeps the DLLs and licence files in
  `target/onnxruntime/`. The first build needs a network connection and about 215 MB of
  download. `cargo clean` removes them.
- **Bundling:** `src-tauri/build.rs` copies them to the git-ignored `src-tauri/runtime/`,
  the licence files to `licenses/` in it, and `src-tauri/tauri.windows.conf.json` bundles
  them. `tauri_build` also puts the DLLs beside the executable in development builds.
- **Tests and examples** run from cargo's own folders, so they call
  `runtime::set_library_dir` with the `TRACKING_RUNTIME_DIR` value from the build script.
- **Installer size:** the two DLLs add 36 MB on disk, and about 12.5 MiB to the
  18.8 MiB installer.
- **Loading by full path:** Windows has its own `DirectML.dll` and `onnxruntime.dll` in
  System32. `runtime.rs` loads ours by full path, so those are never used.
- **Missing DLLs:** opening a session returns an error. The app doesn't crash.
- **Telemetry:** ONNX Runtime's is turned off when the environment is created.

`cargo run -p tracking --example bench` and `pnpm tauri build` both work with this setup.
`pnpm tauri build --features runtime-selftest --bundles nsis` builds an installer whose
app, started with `LUNATRACK_RUNTIME_SELFTEST=<report file>`, opens a CPU and a DirectML
session, writes the result and exits.

## Model files are checked first

ONNX Runtime has no switch to turn external weights off. A model loaded from memory looks
for them relative to the working directory, and is refused later and only on some graphs.
So `model_check.rs` reads the file first and refuses any tensor stored outside it, including
tensors in subgraphs and functions. Custom operators are refused by ONNX Runtime, because
none are ever registered.

## Timings

Measured with `crates/tracking/examples/bench.rs` on a Ryzen 5 5500X3D and an
RX 6700 XT, idle, on fixed noise: 20 warm-up runs, then 200 timed. These are upstream models,
which aren't in this repo.

### One after another, in milliseconds

| Model | Input | CPU 1 thread p50 / p95 | CPU 2 threads | CPU 4 threads | DirectML p50 / p95 |
|---|---|---|---|---|---|
| Babble `faceModel` | 224 | 17.93 / 20.10 | 10.24 / 11.53 | 7.94 / 9.34 | 1.38 / 6.90 |
| LEAP `pfld-sim`, one eye | 112 | 9.73 / 10.59 | 6.08 / 7.30 | 5.22 / 6.65 | 1.55 / 7.74 |
| NEXT `HYBRID` | 160 | 2.75 / 3.36 | 2.32 / 2.74 | 2.53 / 3.34 | 0.79 / 4.51 |
| NEXT `TINY_SMALL` | 128 | 1.71 / 1.96 | 1.22 / 1.43 | 1.14 / 1.42 | 0.60 / 3.68 |
| NEXT `TINY_MINI` | 96 | 0.63 / 0.86 | 0.50 / 0.63 | 0.58 / 0.82 | 0.60 / 0.90 |
| NEXT `TINY_MICRO` | 64 | 0.34 / 0.53 | 0.31 / 0.43 | 0.37 / 0.57 | 0.42 / 0.83 |
| NEXT `TINY_NANO` | 64 | 0.17 / 0.29 | 0.18 / 0.23 | 0.20 / 0.34 | 0.35 / 0.68 |

### Paced like the cameras, in milliseconds

A run every 40 ms, or 20 ms for LEAP, since it runs twice per frame. The GPU drops its clocks
between runs, so DirectML is several times slower than when it runs back to back. The CPU
barely changes.

| Model | CPU 1 thread p50 / p95 | CPU cores used | DirectML p50 / p95 | CPU cores used |
|---|---|---|---|---|
| Babble `faceModel` with NEXT `HYBRID` alongside | 18.61 / 21.93 | 0.55 for both | 12.53 / 24.01 | 0.02 for both |
| NEXT `HYBRID` with Babble alongside | 3.55 / 4.83 | as above | 6.87 / 16.46 | as above |
| Babble `faceModel` alone | not measured | | 6.05 / 13.00 | 0.01 |
| NEXT `HYBRID` alone | 2.87 / 3.40 | 0.07 | 2.20 / 5.13 | 0.01 |
| LEAP `pfld-sim` alone | 9.86 / 12.21 | 0.48 | 3.53 / 8.66 | 0.02 |

What this means:

- **The GPU's gain is CPU time, not always speed.** NEXT is as fast on one CPU thread. The
  face model and LEAP use about half a core on the CPU, and almost nothing on the GPU.
- **Benchmarks have to be paced.** Back-to-back runs make DirectML look far better than it
  will be in use.
- **More threads help little.** Four threads cost more CPU in total, and do nothing for NEXT.

### DirectML gives the same answers

The first outputs match the CPU's to about 4 or 5 significant digits on the same input. For
example, Babble's first output is 2.91366 on the CPU and 2.91367 on DirectML. Windows' GPU
counters showed the process using the card's 3D engine during a DirectML run.

### No DirectML gate

Two DirectML sessions ran at once with no errors, each from its own thread, and a lock
between them made no clear difference, in milliseconds:

| Babble with NEXT, paced at 40 ms | Babble p50 / p95 / max | NEXT p50 / p95 / max |
|---|---|---|
| No lock | 12.56 / 20.58 / 24.49 | 7.43 / 14.54 / 23.95 |
| No lock, second run | 12.53 / 24.01 / 27.53 | 6.87 / 16.46 / 27.86 |
| Lock | 11.61 / 20.51 / 29.45 | 6.76 / 21.65 / 30.95 |
| Lock, second run | 11.06 / 21.81 / 39.82 | 6.48 / 18.52 / 40.00 |

So the app has no gate. The time includes waiting for the lock. The soak in T8 checks this
over a longer run.

## From frame to axis value

```
frame-forwarder ──tap──► FrameSlots ──► tracking-eye thread  ──┐
                                   └──► tracking-face thread ──┴─► TrackingSource ──► Engine
```

- **The tap** runs before the frame forwarder takes the webview's lock, so a slow webview
  can't delay tracking. It copies a frame only while a loaded model needs that camera.
- **`FrameSlots`** keeps only each camera's newest frame, so a slow model skips frames
  instead of falling behind.
- **Each slot has its own thread,** so a face run can't delay the eyes. The thread blocks
  while no model is loaded, so an idle app costs nothing.
- **Crops:** models read each camera the way the Tracking page shows it: the crop
  rectangle is stretched onto the whole square, with the same transform as `src/lib/render.ts`.
  Outside the frame is the frame's mean brightness.
- **Resizing** is bilinear over the four nearest pixels, like OpenCV's `INTER_LINEAR`,
  because that's how the models' authors fed them.

### What each adapter does

| Type | Runs | Values |
|---|---|---|
| Babble face | Per new face frame | The registry's output or difference |
| ETVR LEAP | Per new frame, one eye per run | Gaze is the pupil on -1..1, lid is the eye aspect ratio. A quality gate can drop a frame's gaze. No brow or squeeze |
| ETVR NEXT | Per new frame of either eye, both in one run | Named by the file's metadata. Curves apply to brow, lid and squeeze |

- **NEXT and the other eye:** the cameras aren't synchronized and a waiting pair would
  rarely match, so a run uses the other eye's latest frame. A missing eye is all black.
  Only eyes with a new frame report values, because repeating a value under a new time would
  make a filter see a change that didn't happen.
- **NaN:** non-finite outputs are dropped per axis, because one sticks in a filter for good.
- **Gaze direction:** the crop's angle, and the camera flips where a build needs them, are set so
  the picture shows the eye as someone facing the user sees it (for the left eye the nose is on the
  left of the picture, for the right eye on the right, brow at the top). Each adapter gives gaze
  with positive x = right and positive y = up for such a picture: LEAP is `1 - 2·p6`, and NEXT is
  as the model gives it (to be checked on the rig). There are no gaze flips.
  Because the LEAP sign changed with this rule, LEAP gaze
  calibrations saved before were cleared once, on the first start after the change, as the NEXT
  eyelid calibration was cleared for the squeeze change. The saved LEAP gaze is dropped, the live
  one is reset when LEAP is the calibrated type, and the UI asks the user to set the flips and
  calibrate gaze again.

### Puffs of one cheek

Babble's 240 px face model reads a puff of both cheeks, but takes a puff of one for the mouth
pulled to the other side: `mouth_x` goes to 0.6–0.8 and the cheek stays near 0. The 224 px model
before it does read one cheek. So the face slot can take a second face model just for that
(`cheekModelId` in `tracking.json`, off by default). The user imports it like any other model.

- **When it runs:** only while the first model's mouth looks pulled to one side
  (`|mouth_x| > 0.25`) and for 9 frames after. On recordings of one user that was up to 2% of
  the frames at rest, none with both cheeks puffed, and 1% of a recording with speech. A puff
  of one cheek, a mouth pulled sideways and a strong one-sided smile keep it running.
- **What it changes:** only the cheek away from the pull, which gets the higher of the two
  models' values. The other cheek and every other axis stay the first model's.
- **On the CPU** it runs on every third of those frames, and its last value holds in between,
  because both models on one thread take longer than a frame.
- **Cost**, with the 240 px and 224 px models: a frame where both run took 4.5 ms instead of
  2.3 ms on the GPU, and 38 ms instead of 21 ms on one CPU thread. The slot's run time covers
  both, and its developer stats show the share of frames over 2 s (`cheekRuns`).
- **Known limit:** the mouth really pulled to the right, without a puff, still read up to 0.42
  on the left cheek. A cheek puff range that starts near 0.4 hides that.
- **Failures:** a second model that can't be read or opened, or fails 3 runs in a row, is left
  out and the status says why (`cheekError`). The face slot keeps running.

The numbers come from four recordings of one user, so other faces may need other limits. The
rule is in `crates/tracking/src/cheek.rs`.

### LEAP lid and quality gate

- **Lid:** the eye aspect ratio, `(|p1−p5| + |p2−p4|) / (2·|p0−p3|)`: the two lid openings
  over the corner-to-corner width, so it doesn't change with the eye's size in the crop.
  About 0.3 open and near 0 closed. It replaced a raw lid distance on another scale, so LEAP
  eyelid calibrations were cleared once, like the gaze for its sign change, and the UI asks
  for a new eyelid calibration.
- **Quality gate:** a frame's gaze is dropped when a point is outside [−0.1, 1.1], the eye's
  width is more than 25% off the median of its last 90 frames (once there are 15), or the
  pupil is outside the eye outline grown by 50% around its middle. The lid still goes
  through, since a closing eye is exactly when the pupil goes away. Without new gaze keys the
  engine holds the last gaze. The tile's landmarks turn to the warning color on such a
  frame, and the slot's developer stats show the share of refused frames over 2 s
  (`gazeRefused`, null for models without a gate). The thresholds are estimates.

### Landmarks on the previews

LEAP also returns its seven points (`EyeLandmarks`: 0 to 5 round the eye, 6 the pupil, on
0..1 of the crop it read). The worker keeps each camera's newest set, numbered so a reader
can tell a new one; a load or unload clears them. `Tracker::landmarks` hands out a set only
while it is at most 500 ms old, so a stopped model or camera takes its outline away. The app's
`subscribe_landmarks` runs a thread only while the frontend is subscribed: every 33 ms it sends
the cameras whose set changed, with `null` once one has none. NEXT and the face model place no
points.

### Recording and replay

For tuning, developer mode can record the raw 224 frames before the crop (`recording.rs`,
`recorder.rs`) and play them back as the models' input (`player.rs`).

- **File:** `LTREC` magic with a version byte, a JSON header (start time, cameras, each
  camera's crop at the start, and the device's camera settings as the page knew them),
  then frame records (stream, µs since the start, pixels) and crop-change records. A file
  cut off by a crash reads up to its last whole record. Files go to `recordings/` in the
  state folder, named after the local time; an existing one is never overwritten.
- **Recording** copies each live frame of a chosen camera into a bounded queue that a
  writer thread drains, so the decode threads never wait for the disk. A full queue drops
  the frame and counts it. A recording ends at its time limit (10 s to 10 min) or when
  stopped. Both eyes at full rate write about 6 MB a second.
- **Replay** plays a file at its own pace, looping if asked. While it runs the live frames
  reach neither the models nor the page: the replayed ones take their place (to the page
  at most 30 a second per camera, with epoch 0), and calibration runs on them as on live
  frames. The crops are the ones set now, not the recorded ones, so a crop can be tuned on
  the same frames.
- **`replay_eval`** runs an eye model over a file as fast as it goes, with the recorded
  crops (or `--full`), and prints per eye the percentiles of gaze and lid, and how often
  the quality gate dropped the gaze:

  ```text
  cargo run --release -p tracking --example replay_eval -- <recording.ltrec> <model.onnx> [--kind leap|next] [--full] [--dml]
      [--calibration <calibration.json>] [--lid closed,open[,wide]] [--dead-zone 0.25] [--csv <out.csv>]
  ```

  With `--calibration` the values also run through the calibration engine, at the recorded
  times and with only the recorded eyes active, and it prints the mapped gaze, the lid's gaze
  factor, the lid before and after the clamp, and the engine's eye widen. `--lid` replaces both
  eyelid sides' range (Simple mode) and their wide level (the third value; without one the
  engine's fallback), so stale saved levels don't skew the numbers; `--dead-zone` replaces the saved widen dead zone; `--csv`
  writes one row per eye frame.
- **`face_eval`** does the same for a face model. It prints the run times and the highest
  cheek puffs, and `--csv` writes both cheeks per frame, to check a cheek puff model:

  ```text
  cargo run --release -p tracking --example face_eval -- <recording.ltrec> <model.onnx>
      [--cheek <model.onnx>] [--dml] [--threads 1] [--csv <out.csv>]
  ```

### Timing and missing cameras

Frames carry no capture time, so arrival time stands in for it. Values reach the engine with
their frame's arrival time rather than the poll's: at 120 Hz polling a poll time would add up
to 8 ms of error to a 40 ms cadence, about 20% noise in a filter's time step.

A camera that delivers nothing for 250 ms counts as missing, and its axes leave the active
mask. No event marks a stream stopping, and age also covers faults, exclusion and recovery.

### Pausing

**Pause tracking** on the Tracking page stops the models and nothing else: capture, the pictures,
recording and the calibration stay as they are.

- **How:** `FrameSlots` takes no frames while paused, so the threads rest as they do while capture
  is stopped. Live frames and replayed ones are both held back.
- **The models stay open,** so tracking goes on with the next frame, and they keep their memory. A
  model chosen during a pause opens and waits.
- **The axes go inactive at once,** as for a missing camera. The engine holds their last values, and
  OSC sends nothing until tracking goes on, so an avatar keeps its last expression.
- **What shows it:** `paused` in the tracking state. A slot's own state stays `running`.
- **It isn't saved.** The app always starts with tracking on.

### Failures

| What fails | What happens |
|---|---|
| DirectML can't open a model | It opens on the CPU, and the status says why |
| 3 DirectML runs in a row | The session moves to the CPU, and the status says why |
| 3 CPU runs in a row, or a file the type refuses | The slot stops and shows the message |
| The cheek puff model, in any way | The face slot runs without it, and the status says why |
| A crash inside a GPU driver | The app ends. It can't be caught, and the CPU fallback only covers returned errors |

Each load gets a new generation number, and results of an older one are dropped, because
their values are on another scale. `panic = "abort"` means a panic would end the app, so the
worker path has no `unwrap`.

### Testing with real models

Weights stay out of the repo, its tests and CI. These tests skip unless
`LUNATRACK_MODEL_DIR` lists the folders that hold them:

```bash
LUNATRACK_MODEL_DIR="<babble folder>;<etvr folder>" cargo test -p tracking --test real_models -- --nocapture
```

## Imported models

Users import ONNX files and say which type each one is. The app ships none, and downloads only
LunaTrack-LEAP, when the user asks for it.

- **Checks at import:** the size comes first, up to 64 MB, from the file's metadata before
  reading it. Then the file is opened on the CPU, and its type's adapter checks its shape and
  metadata, so a wrong file fails at import with a reason rather than later.
- **Where things live:** model files are in `models/` under the app's local data folder, not
  the roaming config folder, because they're large. `tracking.json` in the state folder lists
  them with each slot's choices. A corrupt one moves to `tracking.json.corrupt`.
- **Version:** a released LunaTrack-LEAP file has the metadata `name` (`LunaTrack-LEAP`) and
  `version`. The import keeps the version in `tracking.json`, and the UI compares it with the
  newest release (frontend.md, "New versions"). Every other model has none.
- **Selecting:** importing selects the model if its slot is empty. Models load on their slot's
  thread, so the state shows `loading` and then `running` or `failed`.
- **Automatic processor:** it uses the CPU until T7 adds measuring.
- **A missing stored file** shows as a failed slot with a message.

### Downloading LunaTrack-LEAP

`download_leap_model` gets the newest release from GitHub and makes it the eye model, whatever the
slot had before ([`leap_release.rs`](../src-tauri/src/leap_release.rs)). It's the only place where
the Rust side goes online. The page can't do it, since GitHub's file server refuses other pages.

- **The release** needs exactly one `.onnx` file, whose address must be in the LunaTrack-LEAP
  repository. Its name becomes the model's name, so it should contain the version.
- **The file** must have the size limit of an import, match the SHA-256 that GitHub gives for it,
  pass the checks of an import as LEAP, and hold the version of the release's tag. A file with
  another version is refused, or the app would offer the same release again and again.
- **A stored version** is only selected, without a download.
- **Failures** store nothing. The UI has its own texts for "no release yet" and "no connection",
  which it knows by the start of the message, and shows the message for the rest.
- **Time limits:** 15 s for the answer about the release and 3 min for the file.

## Calibration per model type

Raw LEAP lids and NEXT's lids are on different scales, but `calibration.json` has one range per
axis. So when a slot's model type changes, the slot's items move to `calibrationStash` in
`tracking.json`, and the new type's stash or the defaults take their place. Switching LEAP and
NEXT back and forth keeps both calibrations.

- **The first model** takes over whatever the calibration is, since nothing tells which type it
  was made for.
- **An emptied slot** keeps its calibration, and the next model's type decides.
- **Filters restart** on a swap, so they don't blend values on another scale.

## OSC output

Calibrated values go out as OSC over UDP, in the format the VRCFaceTracking Babble module reads.
It's off by default, and the default target is `127.0.0.1:8888`.

- **The engine doesn't wait for the network.** Each tick copies its values to a latest-value slot,
  and the `tracking-output` thread sends them, so UDP can't add engine jitter. The thread blocks
  while sending is off.
- **Rate:** at most 60 rounds a second. The cameras run at about 25 fps and a round is 60-odd
  datagrams, so more would only add load.
- **Addresses** come from the axis registry. A signed axis split in two sends both directions every
  round, so VRCFaceTracking never holds an old value. `squeeze` goes to `/…EyeSquint`. No model
  gives a widen: the registry's derived rows (`AxisSource::Derived`) send the calibration engine's
  eyelid `widen` to `/…EyeWiden`. Adapters skip derived rows, and a derived row is available
  exactly when the axis it comes from is.
- **Brow:** NEXT's brow is signed around its rest (raised above zero, lowered below), and its
  recenter measures the rest. The module (4.0.0) reads `/…EyeBrow` as a brow lowerer with no input
  for a raised brow, so only the lowered side is sent, as `0..1`; a resting or raised brow sends 0.
- **What the module takes over:** the Babble module decides at its start whether it provides the
  eyes, the face or both, and ignores the rest. LunaTrack asks for what a model is chosen for, so
  an eye tracker of another module stays in use without an eye model here. There are two ways:
  - **Module 4.0.0 and older** go by `IsEyeSupported` in their `BabbleConfig.json`. While eye data
    is sent and that is false, **Settings > Tracking** shows a button that turns it on
    (`src-tauri/src/vrcft.rs`). VRCFaceTracking has to restart to notice.
  - **Newer modules** take `/vrcft/initialize` with two booleans, eyes then face. It goes out every
    second while output is on, also without values, because the module waits for it only 10 s after
    its start. It is sent only to this PC and without a prefix, since the module accepts nothing
    else. Older modules ignore it. A change restarts the module, so a pause or a reload of a model
    doesn't count as one. The settings file of such a module may still say false, and the button
    then shows although the eyes already work.
- **Missing data:** only active axes are sent. Sending stops when nothing is active and resumes by
  itself. Nothing listening at the target is normal while VRCFaceTracking is closed, so it isn't
  shown as an error.
