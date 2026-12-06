# Eye post-processing plan (E1-E3 done; tuning waits for real captures)

Decided 2026-11-08, after comparing this app's tracking options with EyeTrackVR
(ETVR) and Baballonia. Nothing here is built yet. Start it only after the current
tracking-algorithm work in this repo is finished, so two sessions don't edit the
same code.

ETVR and Baballonia are under licences that make ported code a derivative. Write
our own code from the ideas below; don't copy upstream code.

## Pipeline

```
model -> adapter (raw) -> calib engine (filter -> center -> map -> clamp -> lr sync) -> eye post stage -> OSC out
           ^ E1                                                          ^ E3            ^ E2
```

## E1: squeeze into openness

- In the NEXT adapter, on raw values: `openness = eyelid * (1 - squeeze)`, as
  ETVR does. A forceful squint then reads as more closed.
- LEAP has no squeeze output and is unchanged.
- Squeeze is still sent to EyeSquint as well.
- Stored NEXT eyelid calibrations no longer match the new scale. Clear them and
  ask the user to recalibrate.

## E2: eye post stage

A new stage after calibration, in this order:

1. **Closed-eye handling.**
   - **One eye closing:** the less open eye blends toward the other eye's gaze
     plus the left/right offset learned while both eyes were open. The blend
     weight is a smoothstep over lid openness. The offset is a smoothed
     difference, with a time constant of about 0.3 s. A real squint stays
     visible through a wink.
   - **Both eyes closed:** hold the last gaze. ETVR keeps the model's values
     here, because NEXT is trained for blinks. We hold so LEAP behaves too.
2. **Gaze mode** (setting):
   - **independent** (default): each avatar eye follows its own gaze.
   - **fused:** both eyes get the mean of the two calibrated per-eye gazes.
     This works for LEAP and NEXT alike and needs no new calibration axes.
   - **dominant:** both eyes follow the eye the user picks.
3. **Divergence clamp** (on by default, can be turned off). It only has an
   effect in independent mode, because the other modes keep the eyes equal. X
   and Y have separate settings:
   - **X:** no outward divergence, plus a cap on inward convergence.
   - **Y:** a cap on the vertical gap. Past the cap, both eyes are pulled toward
     their mean until the gap equals the cap.

Gaze gets no LR sync. The engine's LR sync skips the gaze item.

Thresholds and caps start as guesses. Tune them on real LunaTrack captures.

## E3: max divergence for LR sync

For every LR-sync item except gaze:

- Per-item setting **max divergence**, with an on/off toggle. Off by default,
  so existing calibrations behave as before.
- Sync weight `w = 1 - smoothstep(0.5 * max, max, |left - right|)`. Each side
  blends toward the mean by `lr_sync * w`.
- The weight drops to 0 at once when the gap opens, so a wink isn't delayed. It
  comes back over about 0.2 s, so it doesn't flicker at the edge.

## Deferred: VR overlay

These wait for an OpenVR overlay that can show calibration dots at known
angles:

- Recenter and recalibrate over OSC, on ETVR's addresses for compatibility:
  `/avatar/parameters/etvr_recenter` and `/avatar/parameters/etvr_recalibrate`.
  - Recalibrate starts only the look-around job.
  - A job started over OSC shows in the UI like one started by a click.
  - It needs beeps, because the PC screen can't be seen in VR.
- Gaze full scale in degrees. Today ±1 means the user's own look-around
  extremes. Real angles need targets at known angles.
- DFR: gaze for PimaxMagic4All, as `/tracking/eye/LeftRightPitchYaw` on UDP 9020.
  Sending it is easy. The hard parts:
  - It needs gaze accurate in degrees.
  - PimaxMagic4All listens only while a known gaze app holds a named Windows
    mutex.

## Not planned

- Native VRChat eye OSC (`/tracking/eye/*`).
- Pupil dilation.
- Dropping corrupted frames (Baballonia's `FastCorruptionDetector`). Our link
  already detects lost chunks.
- EyeWiden emulation. Not now. (Done later as a derived eyelid widen: `EYE_WIDEN_PLAN.md`.)
- Changes to smoothing. It stays as it is.

## Note for testing OSC output

VRCFT-Babble module v3.x has eye support off by default (`IsEyeSupported`). It
also ignores `/LeftEyeSquint`, and it stores `/LeftEyeBrow` without using it.
Version 4.0.0 accepts `/LeftEyeSquint`, `/LeftEyeBrow` and `/LeftEyeWiden`. Test
against v4.
