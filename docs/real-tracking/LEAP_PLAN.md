# LEAP tracking: crop, landmarks, filter, lid and VR calibration

## Context

LEAP is the eye model we use. Comparing the app with ETVR showed these gaps:

- LEAP is sensitive to how the eye is framed, and the app only has a rotation and a zoom about the center.
- Nothing shows what the model sees.
- One Euro runs on raw values, so one strength behaves differently per model and crop. On the LEAP lid, whose raw span is about 0.06, beta does nothing, and the filter is a fixed 1.7 Hz low-pass (about 90 ms of lag on a blink).
- The lid uses points (1, 3) and (2, 4). LEAP's points go round the eye (0 corner, 1–2 upper lid, 3 other corner, 4–5 lower lid, 6 pupil), so (1, 3) runs from the upper lid to a corner. Looking down also reads as closing, in ETVR too.
- Gaze is a linear map from a look-around. It can't undo the x/y mixing and the curvature an angled camera gives.
- Sensor flips and gaze flips are separate settings with no rule between them.

## Decisions (user, 2026-12-03)

| Topic | Decision |
|---|---|
| Crop | Sensor window as now, plus a free rectangle that can turn. It replaces rotation, zoom and pad color. Outside the frame is filled with the frame's mean. |
| Crop applies to | Every model (LEAP, NEXT, face). The model sees what the preview shows. |
| Flips | Sensor `FLIP_X`/`FLIP_Y` only. Rule: the picture shows the eye as someone in front of the user sees it. Gaze flips go. |
| Filter | After the map, in output units (±1, 0..1). |
| Lid | Eye aspect ratio, against an open level learned per gaze direction (L6). |
| Gaze fit | 2D stage (affine plus an xy term), then a monotone curve per axis, saved as graph points the user can edit. |
| VR | In the app: load `openvr_api.dll` and call its function tables directly. No other repository or process. |
| Extras | VR recenter and calibration, a VR preview of target and gaze dots, a quality gate, validation error in degrees, recording and replay for developers. |

Defaults for thresholds, dot angles and full scale are estimates. L5 to L7 ship with them, and tuning on real recordings (L4) waits until the eye assembly is built.

## Milestones

Stop after each one for review. Commit only when asked. Write our own code from these ideas; don't port upstream code.

### L1. Crop core

- `CameraView { rotation, zoom, pad }` in `src-tauri/src/settings.rs` becomes `CameraCrop { cx, cy, w, h, angle_deg }` in frame pixels (224). Old views turn into the matching centered square crop. The default is the whole frame.
- `preprocess::apply_view` becomes `apply_crop`: the turned rectangle is stretched onto the 224 square, bilinear, with the frame mean outside. Resizing to the model's side stays in `Resizer`.
- `FramePainter` in `src/lib/render.ts` draws the same transform, so the tile shows what the model gets.
- `view_of`, `set_views` and their callers carry the crop.

### L2. Crop popup, tile toolbar, flips

- The crop popup holds the sensor window (as now), the crop rectangle on the 224 frame (move, resize from corners and edges, turn by handle or number, reset), and the model's input with landmarks (after L3). A note shows the expected orientation (nose side).
- Under each tile preview: Crop, flip horizontal, flip vertical and LED buttons. Flips and LED duty apply and save at once.
- The View section leaves the settings panel; flips and LED duty leave its sensor section.
- Gaze flips leave the app. LEAP gaze is `x = −(2·p6.x − 1)`, `y = −(2·p6.y − 1)`. NEXT keeps its own sign (check on the rig). Eye gaze calibration is reset once.

### L3. Landmarks on the preview

- Adapters return landmarks per camera in crop space (LEAP: 7 points). The worker publishes them, the service keeps the latest per camera, and a channel sends them to the frontend at up to 30 Hz.
- The tile draws the eye outline (p0..p5) and the pupil, with a toggle. A frame the quality gate refuses shows in another color.

### L4. Recording and replay (developer mode)

- Record raw 224 frames before the crop, with time, camera and the crop and sensor settings of the moment.
- Replay a recording as the tracking input, so crop, model and calibration run the same way each time.
- `crates/tracking/examples/replay_eval.rs` prints lid and gaze statistics and the gate's refusal rate.

### L5. Filter after the map

- Per axis: raw → 2D and lid stages → center → map → filter → clamp → left/right blend → eye stage. The map runs at ingest, so the filter keeps each sample's time.
- `AxisOutput` gains a `raw` stage; jobs collect it instead of `filtered`.
- `strength_params` is tuned again for output units. Eyelids get their own fast default.
- The calibration page shows the stages in the new order.

### L6. Lid model (LEAP)

- Raw lid: `a = (|p1−p5| + |p2−p4|) / (2·|p0−p3|)`.
- Per side: `closed` from the eyelid job's closed window; `open(g) = open_c · (1 + k1·gy + k2·gy² + k3·gx)` learned from open-eye samples of the look-around and the dots (blinks dropped where `a < 0.6 · median`, regularized least squares, bounded coefficients).
- `openness = clamp((a − closed) / (open(g_held) − closed), 0, 1)`, where `g_held` is the gaze when the eye was last clearly open, and its vertical part comes from the more open eye.
- Without learned coefficients the open level is constant, as now.

### L7. Quality gate (LEAP)

- A frame's gaze is dropped, and the last value held, when the pupil is outside the eye outline, the eye width is more than 25% off its running median, or a point is outside [−0.1, 1.1]. The lid still goes through.
- The refusal rate shows in tracking stats.

### L8. VR overlay crate

- New `crates/vr`. `build.rs` fetches Valve's `openvr_api.dll` (BSD-3) with a pinned hash, like the ONNX Runtime fetch.
- `VR_InitInternal2` as an overlay application, then function tables for IVROverlay (create, show, hide, raw image, width, transform relative to the headset, sort order) and IVRSystem (eye-to-head transforms, events for quit).
- API: connect, dot at a yaw and pitch, hide, image. Dots sit 2 m away; each eye's target angle accounts for the eye's offset in the headset.
- Done when a dot shows head-locked at given angles, SteamVR quitting is handled, and the app without SteamVR disables the VR buttons with a note.
- Built on direct FFI after comparing libraries: the `openvr` crate builds Valve's C++ with CMake and bindgen, `ovr_overlay` is unmaintained, and SteamVR's OpenXR has no overlay extension. See `docs/vr.md`.

### L9. VR calibration (gaze)

- From the calibration page, with SteamVR running: recenter on a center dot; a guided look-around following a slow circle and spiral; then 13 dots (a 3×3 grid at ±25° horizontal and ±18° vertical, plus half-angle points on the axes). Each dot settles 0.6 s and records 1 s; outliers go by IQR, blinks are dropped, and the median per eye is kept.
- Fit per side: stage A `u = A·raw + b + c·xy` by ridge least squares toward the targets (degrees over full scale), dropping bad dots RANSAC-style; stage B a monotone curve per axis through the dot positions, saved as graph points. One or two rounds of each.
- The engine applies stage A before center and map. Recenter moves the center only. Without VR, stage A is the identity and the map stays simple.
- `gazeFullScaleDeg` (default 30) says how many degrees ±1 is.
- Done 2026-12-04, on the bench-tested L8 choreography rather than the timings above:
  each dot settles 1.7 s (glide and closing ring) and records 0.8 s. Bad dots are dropped
  one at a time (worst first, while over 2.5·RMS and 2°) instead of RANSAC. Stage B goes
  once, through each row's and column's median, made monotone by pooling. The guided
  look-around is a spiral out, circles at the full scale and a spiral back. Details in
  `docs/calibration.md` 5.3 and `docs/vr.md`.
- Revised after review (2026-12-04): no separate VR menu. The gaze's Auto calibrate is the
  VR sequence recenter → look-around → dots → recenter, applied at the end, available in
  either mode only while SteamVR is connected, and it switches the item to Advanced. The
  Recenter button stays usable without VR; with VR it is a quick (1 s) big-ring recenter
  over the scene.

### L10. Validation and VR preview

- After a fit, five random dots measure the error per eye in degrees, shown in the app and in VR, and kept.
- Preview shows the target dots and the live gaze dots in VR.
- Done 2026-12-04: the check is the fifth step of the Auto calibrate sequence (`gazeCheck`),
  five random dots within ±22° by ±16°, 8° apart, measured through the whole calibration
  (correction, center, map, clamp). Each eye keeps its median and largest miss and the dots.
  The page shows them under the fit line; the headset shows the dots, where each eye
  landed and the medians for 6 s after the run, and again on request. The preview draws
  each eye's final gaze (per eye; no fused dot) over the 13-dot grid, toggled from the
  gaze item while SteamVR is connected.
- Added after review: Auto calibrate starts with a 10 s countdown in the headset under a title
  and three lines of instructions (pixel font, capitals); the quick recenter has none.

## Order

L1 → L2 → L3 and L5 → L6 → L9 depend on each other. L8 is independent of everything else.

## Checks

- Each milestone: `cargo fmt`, `cargo clippy --workspace`, `cargo test --workspace`, `pnpm check`.
- Unit tests: crop transform and migration; aspect ratio and lid model (looking down isn't closing, blinks dropped); 2D fit recovering a turned, sheared and mirrored grid, with RANSAC; filter order; quality gate.
- Real data (deferred): `replay_eval` on LunaTrack eye recordings, once the eye assembly is built. It will need more measures then (jitter, lid by gaze height, eye width spread).
- The user checks UI and VR by hand.
