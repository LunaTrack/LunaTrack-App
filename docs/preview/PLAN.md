# Calibration preview plan

The Preview pane under the calibration list shows the values the app sends (final values, as OSC carries them) on a 3D
VRM avatar. Its larger view adds the camera feeds and LEAP landmarks.

Approved 2026-12-05. Branch `feature/calibration-preview`. Stop after each milestone.

## Decisions

- The avatar is a VRM 0.x file with ARKit-named shape keys and `leftEye`/`rightEye` bones, shipped in `static/models/`
  through Git LFS.
- Mirror view: looking right moves the avatar's eyes to the right of the screen.
- The 3D view fills the pane, which shows no cameras. Maximize moves it into a large dialog with the three cameras
  beside it (changed after seeing thumbnails over the view).
- The preview never changes what the app sends.
- The preview shows both sides of the brow, although only the lowered side reaches VRCFaceTracking.

## Milestones

| | Content | State |
|---|---|---|
| P0 | Survey what each axis means (below) | done |
| P1 | Backend preview stream: a second subscriber slot beside the item watcher, at most 30 Hz. Address names once, then one value array per frame. Values are laid out like the OSC output, except that a negative-only address (the brow) keeps its signed value | done |
| P2 | Frontend types, browser mock, a held subscription like the landmark store (`state/avatarFeed.ts`), and the pure address-to-avatar mapping with easing and tests (`avatar/mapping.ts`) | done |
| P3 | `AvatarView`: three.js and three-vrm, loaded only by the worker, which lives while the pane is open. Write the eye bones and call `humanoid.update()` only (`vrm.update()` would let the model's lookAt and expressions write over the pose), and the weights on every primitive mesh. An eye bone turns 0.4 degrees per degree of gaze. Skip shapes the model lacks. A light that follows the camera (the materials are MToon). Drag turns, right-drag moves, wheel zooms, double-click resets. A worker draws into an OffscreenCanvas, so reading the model and uploading it stay off the page's thread; unused vertices are dropped and the upload runs in steps. Dispose on unmount | done |
| P4 | Pane UI: pause, maximize, and the cameras in the dialog. Only one view exists: it moves into the dialog and back. The dialog does not take `viewHold` | done |
| P5 | Docs: [`frontend.md`](../frontend.md) (the view) and [`calibration.md`](../calibration.md) (the preview stream) | done |

## P0: what the axes mean

All rows of [`axes.rs`](../../crates/tracking/src/axes.rs). "Two-way" means the middle of the range is the resting
face, or the value has two regions with different meanings.

| Axis | Source range and rest | Two-way? |
|---|---|---|
| gaze x, y | -1..1, rest 0 | yes, already signed |
| eyelid (NEXT) | 0 closed, about 0.75 normal open, 1 wide (after the model's curve, then scaled by `1 - squeeze`) | **yes**: above normal open is widening |
| eyelid (LEAP) | eye aspect ratio; only meaningful after eyelid calibration | no |
| brow (NEXT) | 0 fully lowered, 0.5 rest, 1 fully raised (after the model's curve); the app turns it into a signed axis with rest 0 | **yes** |
| squeeze (NEXT) | 0 rest, 1 squeezed | no |
| jaw x, mouth x | two one-way face outputs joined into one signed axis, split again on send | yes, already handled |
| jaw z | forward only; the layout axis is signed and the send drops negatives | no |
| every other face axis | 0 rest, 1 full. Opposites such as tongue up and down are separate addresses. Checked: Baballonia's default range is 0..1 for all of them, and Babble Frame Runtime's mouth models send all zeros as the relaxed face | no |

Only the brow and the NEXT eyelid hide a second direction.

### How a receiver reads the eye addresses

VRCFT-Babble module 4.0.0, from a static read of its assembly:

| Address | Written to |
|---|---|
| `/LeftEyeLid` | eye openness |
| `/LeftEyeSquint` | `EyeSquintLeft` |
| `/LeftEyeWiden` | `EyeWideLeft` (the eyelid's derived widen) |
| `/LeftEyeBrow` | `BrowLowererLeft`, unscaled |

The right and combined addresses follow the same pattern. The module's only brow inputs are the `EyeBrow`
addresses: **it has no input for a raised brow.** Version 3.1.0 ignores the brow.

### Preview mapping

| Address | Avatar |
|---|---|
| face addresses | the shape key of the same name, ignoring case |
| `EyeLid` | `eyeBlink = 1 - v` |
| `EyeSquint` | `eyeSquint = v` |
| `EyeWiden` | `eyeWide = v` |
| `EyeBrow` | signed, rest 0. Up: `browOuterUp = v`, `browInnerUp` = mean of both sides. Down: `browDown = -v` |
| `EyeX`, `EyeY` | eye bones only, per eye, at `v * gazeFullScaleDeg`. The `eyeLook*` shapes stay at 0 |

### Output problems found

1. **Brow meaning differed from the receiver.** The app sent the model's two-way value, and module 4.0.0 reads it as
   "lowered". Fixed on `main`: the brow is a signed axis around its rest, and only the lowered side is sent. A raise
   can't reach this receiver.
2. **Brow calibration assumed one direction.** Fixed with 1.
3. **NEXT widening is lost after eyelid calibration.** Openness 1 is the normal open eye, so anything wider is clipped
   and nothing is sent on `EyeWiden`. Fixed on `feature/eye-widen` for NEXT and LEAP: the eyelid has a derived widen
   axis sent on `EyeWiden` (`real-tracking/EYE_WIDEN_PLAN.md`, `calibration.md` section 5.3, eye widen).
