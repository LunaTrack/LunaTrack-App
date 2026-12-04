# SteamVR overlays

How the app draws calibration dots in the headset. The calibration flows that use it
are planned in [real-tracking/LEAP_PLAN.md](real-tracking/LEAP_PLAN.md) (L8 to L10).

## Linking

`crates/vr` talks to SteamVR through Valve's `openvr_api.dll` from OpenVR 2.15.6,
loaded at run time with `libloading`. There are no bindings: `src/ffi.rs` declares the
handful of functions it calls, by hand, from that release's `openvr.h` and
`openvr_capi.h`.

- **Why not a crate:** the `openvr` crate compiles Valve's C++ with CMake and bindgen,
  and `ovr_overlay` hasn't changed since 2022. SteamVR's OpenXR runtime has no overlay
  extension, so it can't draw over a game.
- **Function tables:** after `VR_InitInternal2`, `VR_GetGenericInterface` with
  `FnTable:IVRSystem_026` and `FnTable:IVROverlay_028` returns C tables of function
  pointers. Entries are read by index, and every index is noted beside its use in
  `ffi.rs`. Moving to another OpenVR release means checking each index and the
  interface versions against that release's `openvr_capi.h`.
- **Events:** `VREvent_t` is 64 bytes on Windows; `PollNextEvent` is told that size
  and refuses another. A compile-time assertion keeps it.
- **Fetching:** `crates/vr/build.rs` downloads the DLL and licence from the tagged
  release on GitHub once, checks their pinned SHA-256 hashes, and keeps them in
  `target/openvr/`. `cargo clean` removes them.
- **Bundling:** `src-tauri/build.rs` copies them to `src-tauri/runtime/` with the ONNX
  Runtime files, and `src-tauri/tauri.windows.conf.json` bundles them. The DLL adds
  about 0.8 MB.
- **Tests and examples** call `vr::set_library_dir` with the `VR_RUNTIME_DIR` value
  from the build script.

## Connection

The app connects as an overlay application (`VRApplication_Overlay`). It draws no
scene of its own and never takes the headset from a game. Connecting starts SteamVR if
it isn't running; checking whether SteamVR is installed (`vr::availability`) does not.

OpenVR has one connection per process, and its interfaces belong to the thread that
connected. `src-tauri/src/steamvr.rs` keeps the `Vr` on a thread of its own, which
polls events every 50 ms while connected, and draws every 11 ms while a dot
sequence runs. When SteamVR closes, the thread acknowledges the quit and drops the
connection, and the status says disconnected.

The eye positions are read at connect, again on `VREvent_IpdChanged`, and once a
second besides, because not every headset driver sends that event.

## Overlays

Every overlay hangs off the HMD (`SetOverlayTransformTrackedDeviceRelative`, device 0),
so it stays at the same angle however the head turns. An overlay at yaw and pitch
sits 2 m from the head origin on that ray, turned to face back at the head, with its
width set from its angular size.

OpenVR's head space has +X right, +Y up and −Z forward. Yaw is positive to the right
and pitch positive up.

Sort order decides what is drawn on top: backdrop, then images, rings, trail and dots.
SteamVR also depth-tests overlays against each other, transparent pixels included.
Two overlays at the same distance in different directions are tilted against each
other and cut through each other, which cut a moving dot in half when its trail sat
at the same distance. So each kind hangs at its own distance, the dot nearest at
2 m, then trail, ring and images 2, 4 and 10 cm behind it, each sized to keep its
angle.

- **Backdrop:** a 4 px opaque square stretched to 150° at 3 m, wider than any
  headset's view, in the theme's `--night`. It hides the scene during calibration and
  preview, as ETVR does.
- **Dots** are 64 px RGBA discs with a dark rim, so they stay visible on bright scenes.
  A dot's image is uploaded only when its color changes; moving it only changes its
  transform.
- **Uploads:** `SetOverlayRaw` is asynchronous, and with too many uploads in flight
  it fails with `VROverlayError_RequestFailed`; uploading every frame broke the
  animation after a few seconds. So nothing that moves uploads per frame: images
  are uploaded once and only transforms, widths, alpha and texel aspect change.
- **Rings** keep their rim's angular width while they shrink, so a smaller ring needs
  an image with a wider rim. Each rim width in whole pixels has an overlay of its own
  (about ten for 7° down to 1.5°), uploaded once by `preload_ring` before the first
  closing, and the ring shows the one it needs and hides the last.
- **Images** (guidance text the frontend renders, later) go behind rings and dots.
- **Per eye:** each eye sits a few centimeters off the head origin. `Vr::eye_angles`
  gives the angle each eye sees a dot under, from the eye-to-head transforms SteamVR
  reports at connect. At 2 m and a 64 mm eye distance, that is about 0.9° inward.

## Dot choreography

`vr::sequence` describes a dot calibration as a pure function of time, after ETVR's.
For each point:

- **Move** (0.5 s): the dot glides from the last point. The ring appears around it at
  7° at the same moment and starts shrinking.
- **Close** (1.2 s): the dot is there; the ring keeps shrinking until it meets the
  1.5° dot, 1.7 s after the move began.
- **Capture** (0.8 s): the ring has closed, and the samples are taken.

The glide is `current += (target − current) · factor` with a factor of 0.12 per frame
at 90 Hz: fast at first, slow at the end. `Timing::glide_share` works the same steps
out for any time, so a late frame doesn't slow the dot. After 0.5 s, 0.3% of the way
is left (0.17° of the grid's longest jump, 53°); the dot keeps closing that during Close
instead of jumping onto the point.

The thread that draws and the job that collects samples both read the same `Frame`
for a moment, so they can't disagree about when Capture runs. The times, sizes and
factor are estimates until people try them.

The developer grid also draws a trail behind a moving dot: a wedge in the theme's
`--ink-dim`, full width (0.8 of the dot) and half opaque at the dot, narrowing and
fading to nothing at its far end. That end follows the dot with the same formula and
a smaller factor (0.05), so it falls behind while the dot rushes off and catches up
after the dot stops: the trail grows, then shrinks away over about a second. One
256×24 image serves every length; the overlay stretches it with its texel aspect
and turns it in its own plane to point along the movement. Shorter than it is wide,
it fades with its length.

## Developer test

Settings → Developer → SteamVR connects, shows the eye distance SteamVR reports, and
switches a test overlay: a dot straight ahead over the scene, or the 13-dot
calibration grid (±25° by ±18°, and half of that on the axes) on the backdrop with the
full choreography, looping. Dot `--star`, ring `--moon`.
`cargo run -p vr --example dots` shows the same grid without the app.
