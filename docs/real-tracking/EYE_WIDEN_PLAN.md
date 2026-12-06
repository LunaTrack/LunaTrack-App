# Eye widen and look-down lid plan (W0-W4d done; W5 in progress)

## Context

- VRCFaceTracking's Babble module 4.0.0 (the app's receiver) reads `/LeftEyeLid` as openness with **open = 1.0** and
  `/LeftEyeWiden` / `/RightEyeWiden` as `EyeWideLeft` / `EyeWideRight`. The "0.75 = normal open" convention is only
  VRCFT's avatar parameter `v2/EyeLid = Openness·0.75 + EyeWide·0.25`; ETVR uses it only when it writes avatar
  parameters directly. So the app's openness scale is right; what is missing is EyeWiden.
- Today nothing is sent on `/…EyeWiden` (`crates/tracking/src/axes.rs:234`). The eyelid job sets the range to
  `[closed median, open median]` (`crates/calib/src/jobs.rs:958`), and the Unit clamp cuts everything above open
  (`engine.rs:390`, again in the L/R blend `engine.rs:749`). NEXT's own widening (raw ≈0.75 normal, 1.0 wide) is lost;
  LEAP has no widen at all. LEAP is the primary recommended model.
- Measurements (below) show LEAP widen is a strong, clean signal, but also that the lid-by-gaze model is far too weak
  when looking down. Widen is only as reliable as that correction, so both are fixed here.
- References (read from local clones of the upstream projects):
  Babble Frame Runtime `runtime/src/model/postprocess/eye_post.cpp`
  (`OpennessCalibrator`: `lid = min(ratio,1)`, `widen = clamp((ratio−1)/(ceiling−1))`, `widen_seed` 0.15,
  `widen_ceiling_max` 1.6); ETVR `eyetrackapp/eye_processor.py` (`remap_leap_lid_openness`, smoothstep widen).

## Decisions (user, 2026-12-06)

| Topic | Decision |
|---|---|
| Models | Widen for both NEXT and LEAP. |
| Wide level | Guided "open wide" phase in the eyelid job; fallback when missing or failed. |
| Dead zone | Configurable, default **25%** of the open→wide span; retest after implementation. One setting for both eyes. |
| Widen on/off | One switch for both eyes, default on. |
| No lid-by-gaze model | Send widen anyway (same dead zone). |
| Look-down | Changed in W2 (see there): correct the lid down to about the lowest dot only; a relaxed eye looking further down reads partly closed. No low dot row. |
| Wording | Advanced/technical names (e.g. "Widen dead zone"), like Min cutoff / Beta. |
| Branch | Merge `feature/calibration-preview` into `main` (`--no-ff`) first, then branch `feature/eye-widen` from `main`. |

## Measurements (2026-12-06, left eye only; the right camera isn't built yet)

LEAP model `pfld-sim.onnx` (app model id `18e52cbf1075df4c-2`, imported into the app's local models folder). Clips
`A, B, C, D, E, E2 .ltrec` in `recordings/` in the app's state folder (developer's machine), 30 fps,
camera 0 only, ~15 s each (D ≈ 8 s), all with a few blinks. Values from
`cargo run --release -p tracking --example replay_eval -- <clip> <model> --kind leap --dml`: raw eye aspect ratio
and raw gaze, before any calibration.

| Clip | What | Raw gaze y p50 | Lid p25 | Lid p50 | Lid p75 |
|---|---|---|---|---|---|
| A | relaxed, straight | 0.19 | 0.5797 | 0.5825 | 0.5847 |
| B | wide, straight | 0.15 | 0.6615 | 0.6660 | 0.6723 |
| C | relaxed, look up 20–30° | 0.39 | 0.6155 | 0.6177 | 0.6198 |
| D | wide, look fully down | −0.36 | 0.6196 | 0.6319 | 0.6489 |
| E | relaxed, lowest preview dot | −0.07 | 0.5013 | 0.5055 | 0.5092 |
| E2 | relaxed, look fully down | −0.24 (p25 −0.33, p75 −0.17) | 0.3107 | 0.3164 | 0.3215 |

Saved left calibration at the time: eyelid range `[0.1451, 0.5473]` (stale: A's relaxed median is above "open");
`lidByGaze` up 0.1995, upSquared −0.1224, side 0.0115. Gaze is auto calibration plus the user's fine-tune in the
preview — **back up `calibration.json` before any recalibration**; a look-around drops the side's dot fit.

Derived (closed = 0.145, open = A = 0.5825, span 0.4375):
- Neutral noise (A IQR) **0.005**. Widen step straight (B−A) **+0.084** = 17× noise, ratio 1.14×, **19% of span**.
  Ranges don't overlap (B p25 0.6615 > A p75 0.5847).
- Look up (C−A) **+0.035** = 42% of the straight widen step. The factor a relaxed eye needs is `raw / open`:
  C ≈ **1.061**.
- Look down relaxed drops: 0.58 (straight) → 0.51 (lowest dot, factor needed **0.868**) → 0.32 (fully down, factor
  **0.543**). Fully down the gaze is unreliable (see W2), so that last step is not corrected.
- Widen step looking down (D−E2) **≥ +0.32** raw.
- Fallback wide level: Babble Frame Runtime seed 1.15× open; LEAP measured 1.14× / 19% of span. Use
  `wide = open + 0.2·(open − closed)` for both models.

## Milestones

Stop after each one for review. Commit only when asked. Branch `feature/eye-widen`. Save this plan into the repo as
`docs/real-tracking/EYE_WIDEN_PLAN.md` in W0 (same content; no absolute paths) and keep its status line current.

### W0. Branch and plan doc
- With the user's go-ahead: `git switch main`, `git merge --no-ff feature/calibration-preview`, then
  `git switch -c feature/eye-widen`. Leave the untracked `docs/real-tracking/TERMS_DRAFT.md` alone.
- Add `docs/real-tracking/EYE_WIDEN_PLAN.md`.

### W1. Offline evaluation through the engine
Extend `crates/tracking/examples/replay_eval.rs` (keep its current output):
- `--calibration <file>`: run each frame's `RawFrame` through `calib::Engine` with that calibration (same order as
  the live service: adapter → `Engine::ingest` → outputs), and print percentiles of the mapped gaze, final lid and
  (after W3) widen per eye.
- `--lid closed,open[,wide]`: override the eyelid side's range (and wide) so stale saved values don't matter.
- `--csv <file>`: per-frame `t, raw gaze x/y, raw lid, mapped gaze x/y, lid factor, final lid, widen`.
- Run A–E2 with the user's `calibration.json` (read-only copy) and `--lid 0.145,0.5825,0.666` as the **baseline**;
  record the table in the plan doc.
- `--dead-zone`: until W3 the tool printed a widen **estimate**,
  `smoothstep(1 + dz·(W − 1), W, value)` on the filtered, unclamped mapped openness, with `W = (wide − closed) /
  (open − closed)` (fallback `wide = open + 0.2·(open − closed)`). Since W3 it prints the engine's widen, and
  `--dead-zone` replaces the saved `eye.widenDeadZone`. The lid factor is read back from the engine's moved sample
  (`centered`).

#### W1 baseline (2026-12-06, done)

Saved calibration (left gaze: Graph mode, gaze fit on, curve ends at y = −0.927 for centered −1) with
`--lid 0.145,0.5825,0.666 --dead-zone 0.25` (widen from 1.048 to 1.191 mapped). Medians (p50):

| Clip | Raw gaze y | Mapped gaze y | Lid factor | Lid value (unclamped) | Lid final | Widen est. |
|---|---|---|---|---|---|---|
| A relaxed straight | 0.19 | 0.10 | 1.020 | 0.974 | 0.974 | 0.00 |
| B wide straight | 0.15 | 0.02 | 1.007 | 1.181 | 1.000 | 0.99 |
| C relaxed up | 0.39 | 0.55 | 1.075 | 0.981 | 0.981 | 0.00 |
| D wide fully down | −0.36 | −0.927 (pinned) | 0.712 | 1.805 | 1.000 | 1.00 |
| E relaxed lowest dot | −0.07 | −0.67 | 0.813 | 1.098 | 1.000 | **0.28** |
| E2 relaxed fully down | −0.24 | −0.90 (p25 pinned at −0.927) | **1.000** | 0.392 | 0.392 | 0.00 |

First reading of the baseline (superseded by W2's analysis below): the held-gaze gate looked like a bug, the mapped
gaze saturates at the curve's end (−0.927 for D and E2), and the quadratic over-corrected E (factor 0.81 where 0.87
is needed: lid 1.10, false widen 0.28). Straight and up were fine: A 0.974, C 0.981; B widen 0.99.

CSV columns: `t_s, side, raw_gaze_x, raw_gaze_y, centered_gaze_x, centered_gaze_y, raw_lid, gaze_x, gaze_y,
lid_moved, lid_factor, lid_value, lid_final, widen` (the centered columns were added in W2).

### W2. Lid-by-gaze model for looking down (done 2026-12-06)

Analysis with the gaze before the curve (`centered_gaze_y`; Graph mode with center 0 and range ±1, so it is the
model's gaze):

| Clip | Gaze y p25 / p50 / p75 | Spread (IQR) | Raw lid p50 | Factor needed (raw / open) |
|---|---|---|---|---|
| A relaxed straight | −0.085 / −0.048 / −0.027 | 0.06 | 0.583 | 1.000 |
| C relaxed up | 0.366 / 0.379 / 0.391 | 0.03 | 0.618 | 1.061 |
| E relaxed lowest dot | −0.582 / −0.571 / −0.562 | **0.02** | 0.506 | 0.868 |
| E2 relaxed fully down | −1.106 / −0.938 / −0.808 | **0.30** | 0.316 | 0.543 |
| D wide fully down | −1.193 / −1.165 / −1.101 | 0.09 | 0.632 | (wide) |

- Binned by gaze, the relaxed lid is flat at 0.31–0.32 from gy −1.2 to −0.7 and jumps to 0.51 at −0.6. Fully down
  the relaxed lid hides the pupil: the gaze reading scatters (IQR 0.30 vs 0.02 at the lowest dot) while the lid stays
  put. Correcting there would follow noise and make the lid and widen flicker.
- The quadratic is fine over the reliable range once it reads the gaze before the curve: refit on A, C, E gives
  up 0.177, upSquared −0.061, side −0.013, with factors A 0.991, C 1.059, E 0.879 (needed 1.000, 1.061, 0.868).

Decisions (user, 2026-12-06): correct down to about the lowest dot only; a relaxed eye looking further down keeps
the last trusted gaze and reads partly closed (≈0.47 with the gaze held at E), never wide. No low dot row (it would
land in the unreliable zone, and its relaxed samples fall under the fit's blink filter). No asymmetric model.

Done:
- `lid::model_gaze` (`crates/calib/src/lid.rs`): the corrected gaze after the center and the Simple-mode range,
  before any curve and clamp, bounded to ±`GAZE_LIMIT` (1.5); NaN reads 0.
- The engine's held gaze (`update_lid_stage`) and both fit sites (look-around `fit_lid_by_gaze`, dots
  `apply_dot_fit` through stage A only) use it. The held-gaze gate (`LID_OPEN_ENOUGH` 0.6, judged with the factor
  of the held gaze) is kept: it is what holds the last trusted gaze looking far down.
- Saved models were fitted on the mapped gaze; they are now read on the model gaze. The difference is small for the
  saved left model; the next look-around or dot calibration refits it.
- Tests (`crates/calib/tests/lid.rs`): the model reads past a flattened curve, `model_gaze` bounds, a relaxed lid far
  down keeps the last trusted gaze.

Offline check (calibration copy with the refit model, `--lid 0.145,0.5825,0.666`, dead zone 0.25; p50):

| Clip | Lid factor | Lid value | Lid final | Widen est. |
|---|---|---|---|---|
| A | 0.992 | 1.011 | 1.000 | 0.00 |
| B | 0.976 | 1.230 | 1.000 | 1.00 |
| C | 1.057 | 1.003 | 1.000 | 0.00 |
| D | 0.710 | 1.828 | 1.000 | 1.00 |
| E | 0.879 | 0.987 | 0.987 | 0.00 (p98 0.00) |
| E2 | 1.000 (no trusted gaze in a lone replay) | 0.392 | 0.392 | 0.00 |

Blinks are unchanged: minimum final lid A 0.327 (baseline 0.319), B 0.062 (0.063), C 0.424 (0.415), E 0.300
(0.327). At 30 fps the camera catches few frames of a blink: the lowest raw lids are 0.20–0.28 against closed 0.145.

### W3. Widen in the calibration engine
Add widen as a **derived Unit axis** of the eyelid item so the engine, filter, outputs, preview stream, OSC and the
calibration page all carry it without special paths; the openness axis and everything that reads it stay ≤ 1 and
unchanged (`eye.rs`, `LID_OPEN_ENOUGH`).
- Layout (`crates/calib/schema/default_layout.json` eyelid item): add axis `widen` (`domain: unit`,
  `fastFilter: true`) with a new layout flag `derived: true` (layout parser `crates/calib/src/layout.rs`; docs
  `docs/calibration.md` layout tables). A derived axis has no model source and no user-editable range/curve.
- Engine (`crates/calib/src/engine.rs`): when the eyelid openness raw sample arrives, feed the same raw value to that
  side's widen slot, with the same `open_factor` (so the gaze correction applies first). The widen slot's map is
  fixed, not from stored params: `t = (x − lo) / (wide − lo)` with `lo = open + deadZone·(wide − open)`, output
  `crate::eye::smoothstep(0, 1, t)` (reuse `eye.rs` `smoothstep`). `open`/`closed` come from the eyelid side's
  openness range, `wide` from the stored wide level or the fallback `open + 0.2·(open − closed)`. Widen is 0 when the
  setting is off. L/R sync: blend widen like openness when the item's lrSync is on.
- Storage (`crates/calib/src/params.rs`): per eyelid side, `wide: Option<f32>` in raw units next to the range
  (serde default → fallback; no migration, old files keep working). Settings: in `EyeSettings` add
  `widen_enabled: bool` (default true) and `widen_dead_zone: f32` (default 0.25, range 0.0–0.8, clamped in
  `normalized()`; add a `WIDEN_DEAD_ZONE_RANGE` const).
- Eyelid job (`crates/calib/src/jobs.rs`): phases become countdown → keep open → close → **open wide**
  (`JobPhase::OpenWide`, `EYELID_WIDE_SEC` = 3.0, settle 0.75 s like the closed window). `eyelid_fit` also returns
  the wide median. The wide result is accepted when `wide − open ≥ 0.05·(open − closed)`; otherwise the job still
  saves the open/closed range, keeps `wide` unset (fallback), and reports a non-fatal note ("widen not detected").
- Tests: `crates/calib/tests/engine.rs` (widen 0 at open, 0 inside the dead zone, 1 at wide, gaze correction
  applied, disabled → 0, fallback without `wide`, lid output unchanged and still ≤ 1); `tests/jobs.rs` (three
  windows, wide accepted/rejected, old two-phase expectations updated); `tests/params.rs` (defaults, clamp, old file
  without fields); `tests/layout.rs` (derived flag).

#### W3 done (2026-12-06)

- Layout: `Axis.derived` (serde default false, left out when false). Validation accepts only a unit,
  non-centerable `widen` beside a non-derived `openness` on `eyelid` (`layout::DERIVED_WIDEN`). The default layout's
  eyelid has the `widen` axis (`fastFilter`, label `calib_axis_widen`).
- Params: `SideCalib.wide: Option<f32>` (non-finite dropped); `EyeSettings.widen` (default true) and
  `widenDeadZone` (default 0.25, `WIDEN_DEAD_ZONE_RANGE` 0–0.8); `FALLBACK_WIDE_SHARE` 0.2. `resolve` gives a
  derived axis no params entry and drops a stored one. The settings field is `widen`, not `widen_enabled`.
- Engine: a derived slot has `source` (its openness slot). Each openness sample is fed to it with the openness'
  open factor, params (filter) and the span from `widen_span`. Up to the filter it is the openness' linear map
  (ignoring the map mode, unclamped); after the filter `Slot::widen` applies `smoothstep(lo, wide)` in those mapped
  units. A step before the filter turned noise at the dead zone's end into widen the filter could only average
  upward (E p98 0.23 in a first version). Its clamp is the domain, not the openness clamp. Active exactly when the openness is; a
  frame's own widen sample is ignored. L/R sync blends it like the openness.
- Eyelid job: `JobPhase::OpenWide` after `closeEyes` (`EYELID_WIDE_SEC` 3 s, settle 0.75 s), 11 s in all.
  `wide` is accepted at ≥ `MIN_WIDE_SHARE` (0.05) of the span above open; otherwise it is cleared and
  `JobResult.notes` (serde default, left out when empty) says the eye didn't seem to open wide. Derived axes are
  never job targets.
- Registry, pulled forward from W4 so the workspace tests stay green: `AxisSource::Derived { from }`, rows
  `eyelid/{left,right}/widen` → `/LeftEyeWiden`, `/RightEyeWiden`; `adapter::origin` gives a derived row its
  source's camera, slot and availability; `provided` leaves derived rows out.
- Tests: `crates/calib/tests/widen.rs` (dead zone, wide, fallback, switch, gaze correction first, activity, stray
  sample, L/R blend), `jobs.rs` (wide accepted, rejected or missing with notes, four phases), `params.rs`,
  `layout.rs`, `tracking/tests/axes.rs` (derived rows, 57 addresses).
- The service puts the job's notes into the outcome's `message` on a success (`ok: true`); the UI doesn't show a
  success message yet (W4).
- OSC sends `/…EyeWiden` from W3 on. Until W4 the frontend doesn't know the derived axis (it skips the widen where
  params are missing, `pnpm check` and vitest pass), nor the `openWide` phase of the now 11 s eyelid job.

Offline check (same inputs as W2: refit model, `--lid 0.145,0.5825,0.666`, dead zone 0.25; p50, engine widen):

| Clip | Lid factor | Lid final | Widen p50 | Widen p98 |
|---|---|---|---|---|
| A | 0.992 | 1.000 | 0.00 | 0.00 |
| B | 0.976 | 1.000 | 1.00 | 1.00 (p2 0.00, a blink) |
| C | 1.057 | 1.000 | 0.00 | 0.00 |
| D | 0.710 | 1.000 | 1.00 | 1.00 (p2 1.00) |
| E | 0.879 | 0.987 | 0.00 | 0.00 (mean 0.001) |
| E2 | 1.000 (no trusted gaze in a lone replay) | 0.392 | 0.00 | 0.00 |

All acceptance checks pass. Blinks are unchanged (the openness path is untouched).

### W4. Output, UI and preview
- Registry: done in W3 (see above). Still check `tests/osc.rs` and `tests/preview.rs` cover the widen addresses.
- Show a successful job's `message` (the "didn't open wide" note) in the overlay or the item actions.
- Frontend types and state: `src/lib/api/types.ts` (`JobPhase` gains `openWide`, `EyeSettings` fields, layout
  `derived`), `src/lib/state/calibration.ts` (`DEFAULT_EYE`, `normalizeEye` mirroring the Rust range) + tests;
  mock (`src/lib/mock/calibration.ts`) produces the new phase and a widen value.
- Calibration page: the derived widen axis shows its live value and range bar read-only (no range/curve editing,
  no recenter/auto actions of its own). Check `AxisPanel.svelte`, `RangeBar.svelte`, `CurveEditor.svelte` for where
  to gate on `derived`.
- Overlay (`AutoCalibrateOverlay.svelte:24-56`): branch for `eyelid` + `openWide`, beep on entering it like
  `closeEyes`; strings `calib_auto_eyelid_wide_title/hint` in `messages/en.json` and `ko.json` (the countdown hint
  hard-codes "3 seconds" — keep it correct).
- Settings (`src/lib/components/settings/EyeSettingsGroup.svelte`): "Eye widen" switch and "Widen dead zone" slider
  (0–80%, default 25%) as `SettingRow` + `ValueSlider`, like the full-scale slider; `settings_eye_*` strings in
  `en.json` / `ko.json`.
- Preview (`src/lib/avatar/mapping.ts`): add `Widen` to `EYE_NAME` (`:26`) and map `eyewide{left,right} =
  weight(widen)`; confirm the VRM's eye-wide shape key names. Tests in `mapping.test.ts`.

#### W4 done (2026-12-06)

- Types (`src/lib/api/types.ts`): `Axis.derived`, `SideCalib.wide`, `EyeSettings.widen`/`widenDeadZone`,
  `JobPhase` `openWide`, the outcome message on success. State: `DEFAULT_EYE`, `WIDEN_DEAD_ZONE_RANGE`,
  `normalizeEye` (old settings get the defaults), `defaultCalibration` gives a derived axis no params. The mock runs
  the open-wide phase and sends a widen value.
- Calibration page (`SideSection.svelte`): the widen row is a read-only meter of the sent value (its grey lane shows the
  same value, since its raw is the lid's), with no range chip, copy or reset. Advanced skips it (no params).
- Overlay: `openWide` title and hint; a beep on entering `closeEyes` and `openWide`; hints rewritten for the four
  steps. `ItemActions` shows "Calibrated, but <note>" for a success with a note. Only `en.json` exists with
  strings (`ko.json` is empty), so no Korean strings were added.
- Settings (`EyeSettingsGroup.svelte`): "Eye widen" switch and "Widen dead zone" slider (0–80%, step 5, previewed
  while dragged); the slider hides while the widen is off.
- Preview (`src/lib/avatar/mapping.ts`): `EyeWiden` → `eyeWide{left,right}` (the VRM has `eyeWideLeft`/`Right`).
- Tests: state (defaults, old settings, derived axis without params), mapping (widen shape).

### W4b. Widen as a ratio, rescale floor (done 2026-12-06)

First live test (user, 2026-12-06): widen far too sensitive even at an 80% dead zone, and a relaxed look down
read as widen. The saved left eyelid levels were closed 0.391, open 0.517, wide 0.609: the closed phase missed the
closure (a relaxed look fully down reads 0.32, below "closed") and the open level sat below the relaxed lid (A
0.58), likely from reading the monitor and the late reaction to the beep. That span (0.126 against about 0.44)
magnified every lid move about 3.5 times. The replay also showed two engine bugs:

- `lid::rescale` had no floor: where `open·factor` fell to the closed level the result flipped sign. D (wide, fully
  down) read about −27, so fully closed. Now the span at a gaze is floored at half the one straight ahead.
- The widen ran through the openness' rescale, which pivots on the closed level, so a wrong closed level magnified
  it (E, relaxed lowest dot, widen 1.0). Now the widen is the lid's ratio to the open level at the gaze,
  `a / (open·factor)`, filtered, then `smoothstep(1 + dz·(w − 1), w)` with `w = wide / open`. Fallback wide
  1.15·open (`FALLBACK_WIDE_RATIO`, was open + 0.2·span). Capping the factor at 1 (no down correction in the widen)
  was tried and rejected: it cut D to p50 0.45 and doesn't help a low open level.

Replay (left eye, widen p50 / p98; saved calibration with the saved levels vs `--lid 0.145,0.5825,0.666`, dead zone
0.25):

| Clip | Saved levels, dz 0.8 | Saved levels, dz 0.25 | Baseline levels, dz 0.25 |
|---|---|---|---|
| A relaxed straight | 0.13 / 0.67 | 0.89 / 0.97 | 0.00 / 0.00 |
| B wide straight | 1.00 / 1.00 | 1.00 / 1.00 | 1.00 / 1.00 |
| C relaxed up | 0.00 / 0.00 | 0.51 / 0.65 | 0.00 / 0.00 |
| D wide fully down | 1.00 / 1.00 | 1.00 / 1.00 | 1.00 / 1.00 |
| E relaxed lowest dot | 0.00 / 0.84 | 0.72 / 0.99 | 0.00 / 0.00 |
| E2 relaxed fully down | 0.00 / 0.00 | 0.00 / 0.00 | 0.00 / 0.00 |

With right levels the widen is clean; with an open level below the relaxed lid no widen model can be, so the
eyelid job is fixed next (W4c). The clips may be from an earlier headset fit than the saved calibration; a fresh
clip set in the current fit is needed before tuning defaults. Tests: `tests/widen.rs` (closed level doesn't matter,
looking down, new fallback), `tests/lid.rs` (rescale floor).

### W4c. Eyelid job timing and robustness

Fresh clips in the current fit (user, 2026-12-06, `2_*.ltrec`, 10 s each, left eye, raw lid p50):

| Clip | Raw lid p50 (p25–p75) | Mapped gaze y p50 |
|---|---|---|
| `2_straight_relaxed` | 0.475 (0.471–0.494) | −0.02 |
| `2_up_relaxed` | 0.545 | 0.67 |
| `2_down_relaxed` (lowest dot) | 0.328 | −0.60 |
| `2_fulldown_relaxed` | 0.301 | −0.97 |
| `2_straight_wide` | 0.539 (0.537–0.549) | −0.23 |
| `2_closed` | 0.172; about 0.20 for the first 6 s, then drifts to 0.09 | — |

- The saved levels then were closed 0.199, open 0.545, wide 0.551. Open sits at the relaxed *up* level, so relaxed
  straight read 0.78, and wide was only 1.01 times open, so the widen span was about 1% of the lid: that is the
  "way too sensitive even at 80%". Widen step straight: 1.14 times relaxed again.
- With levels from the clips (`--lid 0.199,0.4746,0.539`, dead zone 0.25) the widen p50 is 0 for every relaxed
  clip and closed, and 1 for wide. Relaxed straight reads 0.98, up 1.0, closed 0.
- A closed eye reads about 0.20 at first and settles lower over seconds, so the closed level should come from the
  first part of the closed window (or a high percentile), not a low one: a blink looks like the first part.
- Looking down is asymmetric: +15% at gy 0.67, −31% at gy −0.60 (slopes about 0.22 up and 0.52 down). The symmetric
  model (up 0.28) gives 0.80 at the lowest dot where 0.69 is needed, so a relaxed lid there reads 0.65.

Plan:

- Per phase: about 10 s to read before the job starts, then 5 s per measured phase (user, 2026-12-06).
- Skip about 1.5 s after each beep (reaction), not 0.75 s.
- Open and wide from the median of their windows; closed from the first part of its window (a closed eye settles
  lower over seconds).
- A measured wide level below 1.05 times open is raised to 1.05 (in the engine too), so a failed wide phase can't
  shrink the widen span to nothing.
- Fail or note when closed isn't clearly below open (a missed closure).

#### W4c done (2026-12-06)

- Eyelid job (`jobs.rs`): countdown 10 s with every step in its hint, then keep open, close and open wide 5 s each;
  1.5 s settle at the start of each window (open too); closed level from the 2 s after the settle; fails when closed
  is above 0.6 of open; wide accepted from 1.05 times open (`MIN_WIDE_RATIO`, `params.rs`), and the engine ignores a
  stored wide level below that for the fallback.
- Lid model (`lid.rs`, user decision 2026-12-06: separate slopes): `1 + up·gy⁺ + down·gy⁻ + upSquared·gy² +
  side·gx`, flat below `downReach` (2nd percentile of the fit's gaze). Old models: `down` absent → `up` both ways,
  no reach. The fit drops the y² term (it traded off against the slopes), balances 0.25-wide vertical bins (weight
  capped at 5), and the ridge is 0.001 (0.02 shrank a slope by about a tenth). `down` limit 0.8. The rescale floor
  went from 0.5 to 0.3 of the span: the lowest dot needs 0.46.
- Frontend: mock phases, overlay strings (the countdown hint carries all steps), `LidByGaze` type.
- Replay of the `2_*` clips with a model fitted from straight, up and lowest-dot relaxed (up 0.21, down 0.48, reach
  −0.69; side kept from the saved model since these clips barely move in x), `--lid 0.199,0.4746,0.539`, dead zone
  0.25, p50:

| Clip | Factor | Lid | Widen (p98) |
|---|---|---|---|
| straight relaxed | 1.01 | 0.98 | 0 (0.13) |
| up relaxed | 1.11 | 1.00 | 0 (0.03) |
| lowest dot relaxed | 0.71 | 0.92 (was 0.65) | 0 (0.00) |
| fully down relaxed | 1.00 (no held gaze in the clip) | 0.37 | 0 |
| straight wide | 0.89 | 1.00 | 1.00 |
| closed | — | 0.00 | 0 |

### W4d. VR overlay for the eyelid job

- A dot straight ahead with the phase text, so the open level is taken looking ahead, not at the monitor.

#### W4d done (2026-12-06)

- `VrCalibration::Eyelid` (`src-tauri/src/vr_calibration.rs`): the eyelid job marked `vr`, its 10 s countdown as an
  intro listing the steps, then a dot straight ahead on the backdrop held through the three 5 s steps, with a caption
  per step under it. Captions are new on the VR thread (`steamvr.rs`: `Caption`, `CaptionOverlays`; `play` takes
  them).
- Frontend: the eyelids' Auto calibrate starts it when SteamVR is connected (`ItemActions.svelte`), the overlay keeps
  the eyelid steps for a `vr` eyelid job (only gaze jobs use the headset texts and whole-job countdown), a VR countdown
  hint, `VrCalibration` type, mock.
- Not tested in a headset yet: the W5 live test covers it.

#### W5 in progress (2026-12-06)

- Stale docs fixed: `real-tracking/PLAN.md` (EyeWiden now sent), `EYE_POSTPROCESS_PLAN.md` (widen done later).
  `docs/frontend.md` has no eye settings or overlay section, so nothing was added there.
- The user re-ran the gaze Auto calibration and the VR eyelid job. Saved left model: up 0.40, **down 0.036**, side
  0.127, downReach −1.17; eyelid closed 0.122, open 0.421, wide 0.545 (1.30 times open); dead zone set to 0.5.
  The down slope came out near 0, the reverse of the clips (about 0.22 up, 0.5 down), so looking down isn't
  corrected. Cause unknown; the fit's own samples are needed (a recording made during a gaze Auto calibration).
- The `2_*` clips don't match the new gaze fit (straight relaxed maps to about (−0.41, −0.15)), so replaying them
  through it says nothing about live behaviour.
- Caveat on the W4c replay table: its model was fitted in Python from the clips' `gaze_x/gaze_y` (after the curve),
  while the app fits the gaze before the curve (`lid::model_gaze`). Its "lowest dot 0.92" shows the model shape
  works, not what the app's fit gives. A `--fit-lid` flag in `replay_eval` that calls `calib::lid::fit` on
  (raw lid, model gaze) would give the app's numbers.
- `replay_eval --fit-lid` added: fits the model with `calib::lid::fit` on the frames with a gaze and prints the lid's
  ratio to the open level at its gaze, and the widen, in a 3×3 gaze grid.
- Second round (user re-ran gaze Auto and the VR eyelid job, and recorded the gaze Auto run as
  `rec-20261206-220526.ltrec`): saved model up 0.27, down 0.21, side 0.086, reach −0.93; the tool's refit on the
  recording gives up 0.25, down 0.27, side 0.077, so the app's fit is sound. Eyelid closed 0.122, open 0.558, wide
  0.601: the wide step is only **1.077 times open** (the `2_*` clips gave 1.136); dead zone 0.5, so widen starts at
  1.039.
- User report: widen goes high looking into the corners (up or down and to a side). Lid over the open level at the
  gaze, relaxed frames of the calibration recording, by gaze radius (p50 / p90 / p98): under 0.25: 1.01 / 1.04 /
  1.05; 0.5–0.75: 0.97 / 1.05 / 1.13; 0.75–1.0: 0.94 / 1.06 / 1.11; 1.0–1.25: 1.00 / 1.08 / 1.13. The model's
  error grows away from the middle, and even straight ahead the relaxed lid reaches 1.05, above where the widen
  starts. The wide step (7.7%) barely clears the relaxed noise (5%).
- Fix (user decision 2026-12-06, both): (A) the widen span moves up by 0.08 of open per unit of held gaze past
  0.25 (`WIDEN_MARGIN_PER_GAZE`, `engine.rs`); (B) the eyelid job saves the open window's 95th percentile as
  `openCeiling`, and the widen never starts below it (span at least 0.03 wide). Replay of the calibration
  recording, relaxed frames with widen above 0.3: gaze 0.5–0.75 7% → 5%, 0.75–1.0 13% → 1%, 1.0–1.25 9% → 0%,
  past 1.25 18% → 0%. (B) needs a new eyelid run; the saved calibration has no ceiling yet. Tests: `widen.rs`
  (corner margin, ceiling), `jobs.rs` (ceiling saved).

### W5. Docs and live test
- Docs: `docs/calibration.md` (eyelid job with the wide phase; widen axis and the derived flag; lid model section
  updated in W2 for the model gaze), `docs/tracking.md` (OSC output now
  sends EyeWiden; LEAP lid section), `docs/preview/PLAN.md` problem 3 → fixed, `docs/frontend.md` (settings, overlay),
  `docs/real-tracking/PLAN.md:31,180` and `EYE_POSTPROCESS_PLAN.md:90` (EyeWiden no longer "not sent").
- Live test, user does the visual review (no screenshots): back up `calibration.json`; run the gaze auto
  calibration (refits the lid model on the model gaze), redo the fine-tune, run the eyelid job with the wide phase;
  then in the preview: relaxed straight/up/lowest dot → no widen and fully open; relaxed fully down → partly closed,
  no widen; wide straight and wide down → strong widen; blinks still close.
  Tune the 25% default if needed. Check OSC on VRCFT-Babble 4.0.0 (EyeWide moves the avatar).
- Re-run W1's tool on A–E2 with the new calibration and record the final table in the plan doc.

## Order

W0 → W1 → W2 → W3 → W4 → W5. W2 and W3 touch different code (lid model vs. widen axis) but W3's acceptance on
looking down depends on W2.

## Checks

- Rust: `cargo fmt`, `cargo check --workspace`, `cargo clippy --workspace`, `cargo test --workspace`.
- Frontend: `pnpm check`, unit tests (vitest) for state, mapping and overlay text.
- Offline acceptance with the W1 tool (lid range `0.145,0.5825,0.666`, dead zone 0.25):
  - final lid ≈ 1.0 (0.9–1.1) for A, C, E; E2 (relaxed fully down) below 0.7; widen p50 ≤ 0.1 for A, C, E, E2;
  - widen p50 ≥ 0.6 for B and D;
  - blinks: minimum final lid per clip no higher than the W1 baseline (+0.03).
- Live test as in W5.
