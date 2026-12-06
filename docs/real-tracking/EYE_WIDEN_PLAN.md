# Eye widen and look-down lid plan (W0, W1 done; W2 next)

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
| Look-down | Add a low dot row to the VR dot sequence; strengthen the lid model for looking down. |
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
- Look up (C−A) **+0.035** = 42% of the straight widen step. Factor needed at C ≈ **1.08**; the saved model gives
  that only at mapped gy ≈ 0.75.
- Look down relaxed drops steeply: 0.58 (straight) → 0.51 (lowest dot) → 0.32 (fully down). Factor needed at E2 ≈
  **0.39**; the saved model gives at most ≈0.68 even at mapped −1; the limits (up ≤ 0.6, upSquared ≤ 0.6) barely allow
  0.4. Today a relaxed fully-down eye reads ≈0.6 open.
- Widen step looking down (D−E2) **≥ +0.32** raw. With today's weak down-correction, wide-down would be far past full
  widen.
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
- `--dead-zone` (default 0.25): until W3 the tool prints a widen **estimate**,
  `smoothstep(1 + dz·(W − 1), W, value)` on the filtered, unclamped mapped openness, with `W = (wide − closed) /
  (open − closed)` (fallback `wide = open + 0.2·(open − closed)`). The lid factor is read back from the engine's
  moved sample (`centered`).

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

Findings that shape W2:
1. **Held gaze freezes when looking down.** `update_lid_stage` only updates an eye's held gaze while its openness
   is ≥ `LID_OPEN_ENOUGH` (0.6, `engine.rs:36`), and it judges that on the *uncorrected* openness. Looking fully
   down drops the uncorrected lid below 0.6 (E2: 0.39), so the held gaze never reaches the down position and the
   correction can't apply (factor stays 1 in E2; live, it would stay at the last open-enough gaze). The gate must
   use the openness corrected at the current gaze (or the gaze quality gate) instead.
2. **The mapped gaze saturates before the lid stops dropping.** The Graph curve pins at −0.927, so D (raw −0.36) and
   E2 (raw −0.24) both read ≈ −0.93 while their relaxed lids differ a lot. The lid model's input must be the gaze
   before the curve and clamp (the corrected, centered gaze, scaled like the simple map, unclamped), not the final
   mapped value.
3. **The quadratic over-corrects mid-down and can't reach full-down.** At E (mapped −0.67) the factor needed is
   ≈ 0.87 but the model gives 0.81 (lid 1.10, false widen 0.28); at E2 it needs ≈ 0.39. The drop is steep near
   full-down, so the down side needs a shape that stays near 1 at moderate down and falls fast at the end (the
   asymmetric quadratic, or a piecewise-linear curve over the unclamped gaze; choose by fitting the W1 CSVs).
4. Straight and up are fine already: A 0.974, C 0.981; B widen 0.99.

CSV columns (for fitting in W2): `t_s, side, raw_gaze_x, raw_gaze_y, raw_lid, gaze_x, gaze_y, lid_moved,
lid_factor, lid_value, lid_final, widen`.

### W2. Lid-by-gaze model for looking down (`crates/calib/src/lid.rs`, `jobs.rs`, `src-tauri/src/steamvr.rs`)
- Model: split vertical gaze into up and down parts so each side gets its own slope and curve:
  `factor = 1 + up·gy⁺ + up2·gy⁺² + down·gy⁻ + down2·gy⁻² + side·gx` (gy⁺ = max(gy,0), gy⁻ = min(gy,0)).
  Serde: keep reading the old `up`/`upSquared`/`side` fields (`#[serde(default)]`); map an old saved model onto the
  new terms (old up/upSquared apply to both halves) so existing calibrations keep working.
- Limits: let the down side reach a factor of ~0.3 at gy = −1 (needs ≈0.61 measured, plus margin); keep
  `FACTOR_RANGE` (0.3, 2.0). Pick limits from the W1 CSV data, not guesses.
- Fit (`lid::fit`): extend the normal equations to the new basis (`solve` is 4×4 today — generalize to N). Balance
  samples by vertical-gaze bins so the few low-gaze samples aren't drowned by straight-ahead ones; keep the ridge.
- Low dot row: add 3 dots near full-scale down (about −27° pitch at the default 30° full scale; x at −25°, 0°, +25°)
  to `GRID` in `src-tauri/src/steamvr.rs:43-59`. Check that the dot sequence, the gaze fit (`apply_dot_fit`) and the
  VR overlay handle the extra row; update the dot count wherever it is assumed.
- Offline check with the W1 tool (fit the new model from the clips' samples with mapped gaze): corrected relaxed lid
  for **A, C, E, E2 within 0.9–1.1** of open, with no regression on blinks (closed still reads ≤ 0.2).
- Tests in `crates/calib/tests/lid.rs`: old-format deserialization, asymmetric fit recovers a known down slope,
  balance keeps a sparse down range, limits.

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

### W4. Output, UI and preview
- Registry (`crates/tracking/src/axes.rs`): new `AxisSource::Derived`; rows `eyelid/left/widen` → `/LeftEyeWiden`,
  `eyelid/right/widen` → `/RightEyeWiden` (`OscOutput::Direct`). Adapters must skip derived rows. Update the
  "nothing is sent to EyeWiden" comment. Fix tests: `tests/axes.rs` (address count 45 + 10 → +2,
  `leap_provides_gaze_and_eyelids_only`, every-layout-axis-has-a-row), `tests/osc.rs`, `tests/preview.rs`,
  `tests/adapters.rs`.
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

### W5. Docs and live test
- Docs: `docs/calibration.md` (eyelid job with the wide phase; widen axis and the derived flag; lid model section
  with the asymmetric terms and new limits; low dot row in VR dot calibration), `docs/tracking.md` (OSC output now
  sends EyeWiden; LEAP lid section), `docs/preview/PLAN.md` problem 3 → fixed, `docs/frontend.md` (settings, overlay),
  `docs/real-tracking/PLAN.md:31,180` and `EYE_POSTPROCESS_PLAN.md:90` (EyeWiden no longer "not sent").
- Live test, user does the visual review (no screenshots): back up `calibration.json`; run the gaze auto
  calibration with the new low row, redo the fine-tune, run the eyelid job with the wide phase; then in the preview:
  relaxed straight/up/down → no widen and fully open; wide straight and wide down → strong widen; blinks still close.
  Tune the 25% default if needed. Check OSC on VRCFT-Babble 4.0.0 (EyeWide moves the avatar).
- Re-run W1's tool on A–E2 with the new calibration and record the final table in the plan doc.

## Order

W0 → W1 → W2 → W3 → W4 → W5. W2 and W3 touch different code (lid model vs. widen axis) but W3's acceptance on
looking down depends on W2.

## Checks

- Rust: `cargo fmt`, `cargo check --workspace`, `cargo clippy --workspace`, `cargo test --workspace`.
- Frontend: `pnpm check`, unit tests (vitest) for state, mapping and overlay text.
- Offline acceptance with the W1 tool (lid range `0.145,0.5825,0.666`, dead zone 0.25):
  - final lid ≈ 1.0 (0.9–1.1) for A, C, E, E2; widen p50 ≤ 0.1 for A, C, E, E2;
  - widen p50 ≥ 0.6 for B and D;
  - blinks: lid p2 in A still drops below 0.3.
- Live test as in W5.
