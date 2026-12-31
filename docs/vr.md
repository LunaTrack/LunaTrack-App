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

### Automatic connection

The VR thread connects by itself whenever SteamVR runs, without ever starting it: every
3 s while disconnected it connects as a background app, which fails unless SteamVR is
running, lets go, and then connects as the overlay app. After SteamVR closes it waits
10 s before looking again, so it doesn't catch a SteamVR on its way out. Disconnect in
Settings → General → SteamVR turns this off until the next Connect, which, as an
overlay app's connect does, starts SteamVR if needed. The developer test overlay moved
to its own group in Settings → Developer.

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
  headset's view, in the default palette's `--night`. It hides the scene during
  calibration and preview, as ETVR does. The headset keeps the default palette's colors
  whatever the user picks in Settings, so every calibration sees the same light.
- **Dots** are 64 px RGBA discs with a dark rim, so they stay visible on bright scenes.
  A dot's image is uploaded only when its color changes; moving it only changes its
  transform.
- **Uploads:** SteamVR takes 201 `SetOverlayRaw` calls per connection and refuses every
  later one with `VROverlayError_RequestFailed`. It is a total, not a rate: SteamVR's
  client library keeps a memory block for each ("Refusing to create memory block because
  201 blocks are already outstanding" in Steam's `logs/vrclient_lunatrack.txt`), and
  waiting, `ClearOverlayTexture` and `DestroyOverlay` free none (measured with SteamVR
  2.19.7). Only a new connection starts over. So:
  - nothing that moves uploads per frame: only transforms, widths, alpha and texel aspect
    change;
  - an image is uploaded only when its pixels differ from what its overlay holds;
  - `Vr::uploads_left` counts down, and the VR thread connects again when fewer than 100
    are left and nothing shows, or fewer than 43 before a set-up (the most one can need).
    A refused upload sets the count to 0.

  `cargo test -p vr -- --ignored`, with SteamVR running, checks the number.
- **Rings** keep their rim's angular width while they shrink, so a smaller ring needs
  an image with a wider rim. Each rim width in whole pixels has an overlay of its own
  (about ten for 7° down to 1.5°), uploaded once by `preload_ring` before the first
  closing, and the ring shows the one it needs and hides the last.
- **Text** is drawn by the frontend, which has the messages, the user's language and the
  fonts (`src/lib/calibration/vr-text.ts`). Each line is a picture of its own, 28 px per
  degree, sent with the command that shows it as a base64 mask: one opacity byte per
  pixel, its size, and its width in degrees. `src-tauri/src/vr_text.rs` checks it (at most
  2048 by 256 px and 90°) and colors it. Lines are separate because SteamVR also limits
  the size of an upload, without saying where. Images go behind rings and dots.
- **Trigger:** `Vr::trigger_pressed` reads the trigger of every controller with
  `GetControllerState`, the old input call that needs no action manifest. An overlay app
  can't keep a pull to itself, so the game under it sees it too.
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

The developer grid also draws a trail behind a moving dot: a wedge in the default
palette's `--ink-dim`, full width (0.8 of the dot) and half opaque at the dot, narrowing and
fading to nothing at its far end. That end follows the dot with the same formula and
a smaller factor (0.05), so it falls behind while the dot rushes off and catches up
after the dot stops: the trail grows, then shrinks away over about a second. One
256×24 image serves every length; the overlay stretches it with its texel aspect
and turns it in its own plane to point along the movement. Shorter than it is wide,
it fades with its length.

## Calibration in the headset

The gaze's calibration runs in the headset (`docs/calibration.md` 5.3), and the eyelids'
does while SteamVR is connected. The job and its show on the VR thread run on the
calibration service's clock: the service turns the job's start time into an `Instant`, and
the thread draws `frame(now − start)`, so the capture windows the job collects in and the
ring that closes in the headset line up. A finished show stays 0.3 s, then everything
is hidden; Cancel takes it down at once.

The two Auto calibrates are **guided**: they go step by step, and no step begins by
itself. Before each one the backdrop shows a card without a dot: the step's title (3°
letters, `--star`), what to do (2°, `--moon`) and a filled `--star` button that says to
pull the trigger. The step begins when the user pulls the trigger of any controller, or
presses Start, Enter or Space in the app. The job is what waits (`Job::confirm`), and the
VR thread asks it every frame where it is (`Guide`, `VrService::guide`), so the two show
the same step whoever confirmed it. A card stays at least 0.5 s, and a trigger that was
already pulled when it appeared doesn't count. If SteamVR goes away or something else
takes the headset, the job fails and says so. The recenters start at once and have no
card: they are short, and used in the middle of a game.

- **Fast recenter** (the gaze's Fast recenter button while SteamVR is connected): over
  the scene, with no backdrop. A dot straight ahead with a 40° ring that closes onto it
  over 1 s, then the 1 s the recenter takes the median of. Each eye's gaze is centered on
  that eye's angle to the dot at 2 m, from the eye positions SteamVR reports, as the dots
  are.
- **Precise recenter** (its own button, VR only): `Show::Dots` on the backdrop, five dots
  with the calibration's timing: straight ahead, then the four half-way corners (±12.5°,
  ±9°), about 12 s. Each dot is read as a calibration dot is, and only the center moves
  (`preciseRecenter` in `docs/calibration.md`).
- **Auto calibrate**: four guided steps on the backdrop.
  - recenter (2 s, the same large ring), on each eye's angle as above;
  - look-around: `Sweep`, one dot that spirals out from the middle over the first 20%
    of the time (at most 4 s), circles at the gaze full scale on both axes (a turn per
    6 s, about 25°/s at 30°), and spirals back. Reaching the full scale makes the
    look-around's ±1 the same angle the dots use. Its trail ends where the dot was
    0.15 s before;
  - the 17 dots from the middle, each captured in its Capture phase. Each eye's target
    is its own angle to the dot at 2 m, from the eye positions SteamVR reports (read
    again on IPD changes and every second);
  - the check: five dots from the middle with the same choreography, at random places
    within ±22° by ±16° and at least 8° apart (a new draw each run), each eye's target
    worked out as for the 17 dots.

- **Eyelid calibration** (the eyelids' Auto calibrate while SteamVR is connected): the
  eyelid job's three guided steps of 5 s, eyes open, closed and wide, on the backdrop.
  Each shows one dot straight ahead, its ring closed, with the card's title at −6° under
  it, at 0.7 of its size. The dot keeps the gaze ahead while the open level is taken
  (looking down at a monitor lowers the lid). The app beeps when a step begins and when
  it ends, since closed eyes can't see either.

A guided show uploads all its texts when it is set up and only shows or hides them after
that (`Vr::load_image`, `Vr::place_image`), so a card changes on time. It readies the ring
overlays for the largest ring of its steps.

**Text fades.** Every text fades in over 300 ms and out over 200 ms (`Texts` in
`vr_text.rs`), and what replaces a text comes in once that has gone. Together that is the
0.5 s in which a card can't be confirmed yet, so nobody starts a step from a card that
isn't there to read. A finished step's dot and ring fade out with the texts, while a
starting step's dot appears at once, since its time runs from there. Only the overlay's
alpha changes, which uploads nothing. A caption has an overlay of its own, because the
card's title is still fading elsewhere when the caption comes in.

When the sequence succeeds the page asks for the check's result (`show_vr_check`): for
6 s, on the backdrop, a `--ink-dim` ring on each check dot, each eye's dots where its
gaze landed (left `--star`, right `--moon`, 1.2°), and a line per eye above, around 24°,
with that eye's median miss in its color and the app's language (`Left eye: 1.2° off`).
The page can show it again with **Show the check in VR**.

## Preview

**Preview in VR** on the gaze item shows the 17-dot grid as `--ink-dim` rings on the
backdrop and each eye's gaze as a dot in its color, moved every frame (about 90 Hz).
The gaze is what the avatar gets: the calibration engine's final value per eye, read
from the last tick, times the gaze full scale in degrees. Each eye's dot is placed
where that eye, at its SteamVR position, looks at 2 m (`geometry::seen_from`), so a
gaze on a dot's target lands on the dot. An eye without tracking has no dot. The
preview replaces the test and any show, and any calibration, test or check result
ends it; it is off after a reconnect.

## Diagnostics

The VR thread logs to `vr-diagnostics.log` in the app config folder
(`%APPDATA%/dev.renna.lunatrack`), in local time so lines match SteamVR's own logs. A
file over 2 MB at startup moves to `vr-diagnostics.previous.log`. It holds:

- connects, disconnects, and everything set up (test, show, preview, check result) with
  the number of overlays and of uploads left;
- overlay errors with the OpenVR call and the overlay they came from. Drawing that fails
  frame after frame takes one line at the start, one every 5 s, and one when it works
  again or the connection ends;
- turns of the VR thread's loop of 100 ms or more, and once a minute the overlay calls,
  uploads, failures and the slowest call.

A set-up that fails takes down what it already showed, so the backdrop never stays.

## Developer test

Settings → Developer → SteamVR connects, shows the eye distance SteamVR reports, and
switches a test overlay: a dot straight ahead over the scene, or the 17-dot
calibration grid (±25° by ±18°, and half of that on the axes) on the backdrop with the
full choreography, looping. Dot `--star`, ring `--moon`.
`cargo run -p vr --example dots` shows the same grid without the app.
