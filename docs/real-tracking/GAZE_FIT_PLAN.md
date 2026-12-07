# Gaze fit plan (G1-G4 done in code; G4 data next)

Branch `feature/gaze-fit`, from `main` after the recenter fix. The review behind it and the options it chooses between
are kept outside the repository (the gaze calibration findings notes). This file is the plan for this branch.

## Why

After the recenter fix, the dot calibration still misses by a few degrees, and the misses depend on where the eye
looks: upper dots read high, and the user sees the pupil's path bend (looking up, then to the side, reads lower).
Before the fit changes, the data has to show which of these is real and what helps. So this branch first adds a way
to measure, and changes no fit.

## Steps

### G1. Keep a record of each run (done)
- `calib::GazeRun`: per eye and dot (fit dots and check dots), the target, the median raw gaze, the spread (IQR), the
  sample counts and the lid; the fit, curves and centers the run left.
- The dots and check jobs build it from the same open-eye ticks the fit and the check use; a sequence merges its
  steps' records. The auto calibration adds the start time, the eye model and the eye positions.
- The calibration service writes `gaze-runs/run-<ms>.json` in the state folder and never overwrites one.

### G2. Four half-way corner dots (done)
- `GRID` gets (±12.5°, ±9°) last: 17 dots, 10 s longer. With 13 the outer rows have three x values each, so a fit that
  bends along a row passes through them exactly. Putting them last lets an offline fit drop them.
- The fit itself is unchanged.

### G3. Offline evaluation (done)
- `crates/calib/examples/gaze_fit_eval.rs` on one or more run files or folders. Per run and eye: training RMS,
  leave-one-out RMS and largest miss per model; the check dots under each model fitted on all dots; a fit on the first
  13 predicting the four corners against leaving each out of all 17; each dot's miss with its spread and lid; the arc
  (corners' y miss minus the middle dot's, top and bottom rows); and the correlation of the y miss with the lid past
  the lid's own rise with the gaze. A summary of leave-one-out RMS across runs follows.
- Only the current model is in it so far. A new model is one more entry in `models()`.

### G4. Collect and decide (next, the user)
- 3-5 auto calibrations on the LEAP model, some after putting the headset back on, some at another time of day.
- Run the tool over the folder, record the table here, and decide the next step: the second-order stage A (`x²`, `y²`
  with clamped extrapolation, centered features, a 4-term fallback, new fields that default to 0), or another
  direction if the lid explains the misses.

## Checks
- `cargo fmt`, `cargo check --workspace`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`.
- `pnpm check` (the frontend mock's timings follow the 17 dots).
- Live: an auto calibration leaves a new file in `gaze-runs/`, with 17 dots and 5 check dots per eye.

## G4 results

### Run 1 (2026-12-07, LEAP fine-tuned candidate, left eye)

The run used a fine-tuned LEAP model, which cut the misses far more than any fit change could: training RMS 1.51°
and check median 1.34°, against 3.25 to 4.48° and 3.95 to 4.9° with the old model.

| | Current fit | Polynomial only (sketch) | + `x²`, `y²` | + `x²·y` |
|---|---|---|---|---|
| Training RMS | 1.51° | 3.16° | 1.68° | 1.31° |
| Leave-one-out RMS / max | 3.66 / 8.36° | 4.90 / 9.23° | 3.16 / 6.48° | 2.48 / 5.40° |
| Check median (5 dots) | 1.34° | 2.24° | 1.91° | 1.48° |

- **Arc:** the top row's corners read 4.0° lower than its middle; the bottom row's read 0.4° lower. The bend grows
  looking up, which is the `x²·y` shape.
- **Lid:** the correlation of the y miss with the lid, past the lid's rise with the gaze, is +0.19. That is weak, so the
  lid covering the pupil isn't the main cause.
- **Noise:** the dots' IQR is mostly 0.15° or less, so the 1.5° left is the map's shape, not noise.
- **13 vs 17:** a fit on 13 predicts the half-way corners at 2.10°, against 2.56° when each is left out of 17. One run
  can't decide this.
- **Offset:** the check's mean miss is +1.05° in x and +0.09° in y. Watch it in the next runs.
- **The sketch columns** are stage A alone, with no curves: a scratch least-squares fit (ridge 0.05 on the new terms),
  not app code. They show what the terms add, not the final numbers.
- **Reading:** the gain is mostly at the edges, the left-out corners: 8.4° worst becomes 5.4°. Inside the check's area
  the current fit is already about 1.3°.
- **Next:** three more runs to confirm the top-row arc and the gain from `x²·y` before step 3.

### Runs 1-4 (2026-12-07, same model, camera settings and crop)

Fittings: run 1 on its own; runs 2 and 3 back to back without taking the headset off; run 4 after putting it on again.

| Run | Train | LOO RMS / max (current) | LOO RMS / max (+ `x²`, `y²`, `x²·y`, sketch) | Check median (current / sketch) | Arc top / bottom |
|---|---|---|---|---|---|
| 1 | 1.51° | 3.66 / 8.36° | 2.48 / 5.40° | 1.34 / 1.48° | −4.03 / −0.38° |
| 2 | 1.40° | 3.51 / 6.93° | 2.31 / 4.54° | 1.99 / 0.67° | −3.26 / −0.10° |
| 3 | 1.55° | 3.51 / 6.54° | 2.03 / 5.14° | 1.99 / 1.41° | −2.73 / −1.31° |
| 4 | 1.55° | 3.43 / 8.17° | 3.08 / 5.41° | 1.34 / 1.97° | −2.05 / +1.80° |
| Mean | 1.50° | 3.53° | 2.48° | 1.67 / 1.38° | −3.0 / ±1° |

- **Arc:** it shows up on every run on the top row, −2 to −4°. On the bottom row it changes sign from run to run, so
  it is noise there.
- **Second-order terms:** they cut the left-out misses by about 30% on every run, and the worst one from 6.5-8.4° to
  4.5-5.4°. On the check they help on average but not on every run (only 5 dots per run).
- **Lid:** the correlation is +0.19, −0.09, −0.18 and +0.18. It isn't the cause.
- **Check offset:** x is +1.05, +1.08, +0.65 and +0.17°; y is about 0. It is small, and it is unexplained.
- **13 vs 17:** the results are mixed and settle nothing.

**Cross-run.** Each run's saved fit was applied to the other runs' dots and check dots (RMS, °):

| Fit of run ↓, on run → | 1 | 2 | 3 | 4 |
|---|---|---|---|---|
| 1 | 1.94 / 2.49 | 7.53 / 2.56 | 6.47 / 2.18 | 2.89 / 2.30 |
| 2 | 7.32 / 2.04 | 1.60 / 1.62 | 4.37 / 2.29 | 7.92 / 1.99 |
| 3 | 6.45 / 2.57 | 4.06 / 2.24 | 1.61 / 1.61 | 5.51 / 1.93 |
| 4 | 3.11 / 2.17 | 7.70 / 2.01 | 5.70 / 1.94 | 1.59 / 2.06 |

The first number in each cell is without a recenter; the second is with a map-aware recenter on the run's first dot,
the straight one.

- **The raw gaze moves between runs, even without taking the headset off.** Runs 2 and 3 were 2.5 minutes apart in one
  fitting, and the straight dot's raw y still moved from 0.183 to 0.252 (about 4°). An old fit then misses by 4-8°.
- **A recenter takes most of that back.** Another run's fit plus a recenter lands at 1.9-2.6°, against 1.6-2.1° for a
  run's own fit. So the move is mostly a shift, and recalibrating after putting the headset on is not needed.
- **One dot is a noisy recenter.** On run 1, its own fit got worse with the recenter (1.94 → 2.49°). The app's
  recenter takes 0.25 s; a longer window, a median, or more than one dot would steady it.

**Reading.**

- The second-order stage A is worth doing: a steady 30% cut at the edges. The top-row arc is its shape (`x²·y`).
- The larger error in use, though, is the raw gaze moving within minutes, which an aging calibration carries until
  the next recenter. How the recenter measures, and how to keep the gaze from moving (option 2, the corner-relative
  gaze, if the move is the headset slipping), could matter more.
- To tell slip from the model drifting, record frames during a calibration: the corners' positions show whether the
  eye moved in the picture.

### Recenter on five dots (simulated on runs 1-4)

The run's own centre dot and the four half-way corners (±12.5°, ±9°) recenter it under a fit. The result is scored on
the other 12 dots and the 5 check dots (RMS, °). Each dot here is a 0.8 s median, so "1 dot" is already steadier than
the app's 0.25 s recenter.

| Recenter | Own fit, mean (max) | Other run's fit, mean (max) |
|---|---|---|
| None | 1.78 (1.99) | 5.67 (7.90) |
| 1 dot (as now) | 2.09 (2.63) | 2.27 (2.71) |
| 5 dots, offset | **1.92 (2.18)** | **2.10 (2.41)** |
| 5 dots, offset and gain per axis | 2.00 (2.25) | 2.39 (3.07) |
| 5 dots, 2D affine | 2.16 (2.48) | 2.55 (3.38) |

- An offset from five dots beats one dot, by about 0.2° on average and 0.3° at worst.
- A gain or an affine map from five dots fits their noise and does worse. The move between runs is a shift.

## Next steps decided (2026-12-07)

### G5. Two recenters
**Status:** implemented on 2026-12-07 as Fast recenter and Precise recenter, with the grouped actions below; waits on
the user's visual review and a live run.

- **Quick recenter (stays):** the current Recenter button, one dot straight ahead. Its window grows from a 0.25 s mean
  to a 1 s median.
- **Five-dot recenter (new, its own button):** the centre dot and the four half-way corners (±12.5°, ±9°), each held
  like a calibration dot and read as a median. The center moves by the mean of the five offsets, through the map and
  with each eye's own targets, as the quick recenter does since the recenter fix. **Offset only:** the simulation shows
  a gain or an affine map from five dots fits their noise. It takes about 12 s.
- **Names:** the one-dot button is "Fast recenter" in VR (plain "Recenter" on the desktop countdown), the five-dot
  one "Precise recenter". Neither reads as a calibration: both shift the gaze and keep the fit and the curves. An eye
  with fewer than 3 usable dots keeps its center.

### UI note: group the gaze actions
The gaze calibration page already has Auto calibrate, Recenter, Reset center, Preview in VR, Undo and Show the check
in VR. One more button in the same row would wrap button by button and look untidy. Group them by purpose, and wrap
whole groups, never single buttons:
- **Calibrate:** Auto calibrate (primary), Undo.
- **Center:** Recenter, the five-dot recenter, Reset center.
- **Check and view:** Preview in VR, Show the check in VR.

Each group gets a small label or a divider. The fit and check lines stay under the groups. The user reviews the
layout visually.

### G5 result: two precise recenters after re-wearing (2026-12-07)
Two precise recenters on run 4's fit, after the headset was put back on. Miss per dot (deg) after the offset-only
move, in the order center, top left, top right, bottom right, bottom left; `gaze_fit_eval` fits each model on run 4:

| Model | Recenter 1 | RMS | Recenter 2 | RMS |
| --- | --- | --- | --- | --- |
| current (stage A + curves) | 0.67 0.44 2.02 1.69 0.63 | 1.26 | 1.42 0.78 1.36 2.08 1.00 | 1.40 |
| stage A terms, no curves | 0.62 0.33 1.23 2.28 1.08 | 1.29 | 0.44 1.16 1.16 2.61 1.56 | 1.56 |
| second order, no curves | 1.50 2.02 3.65 2.57 2.68 | 2.59 | 1.84 1.33 2.94 2.40 2.02 | 2.18 |

- The right corners miss inward in y both times (top right reads low, bottom right high): the right side is squeezed
  1.5-2° vertically. The left corners are near 1°.
- The second-order fit from run 4 does not fix it and is worse on every dot set: the squeeze is a change of shape
  after re-wearing, which no form of the old fit carries. Only a new dot fit can follow it.
- Within one wearing the second order still cuts leave-one-out RMS from 3.53 to 2.77° (mean of runs 1-4, mostly the
  edges), but not on run 4 (3.43 vs 3.45), and its check median is better on runs 2-3 and worse on 1 and 4.

### G6 check: second order with the curves (2026-12-07)
`gaze_fit_eval` gains "second order + curves": the 7-term stage A, then the app's own curves (`gaze_fit::curves_for`)
on its output. It has no outlier pass yet.

| Run | LOO RMS current / 2nd+curves | Check median current / 2nd+curves | Half-way corners from 13 dots |
| --- | --- | --- | --- |
| 1 | 3.66 / 2.88 | 1.34 / 1.32 | 2.56 / 2.47 |
| 2 | 3.51 / 2.23 | 1.99 / 1.81 | 1.65 / 1.27 |
| 3 | 3.51 / 2.33 | 1.99 / 1.31 | 1.72 / 1.44 |
| 4 | 3.43 / 3.42 | 1.34 / 1.14 | 2.28 / 2.02 |
| Mean | 3.53 / 2.71 | | |

- Within one wearing it is better or equal on every measure of every run, and unlike the second order without curves
  its check is never worse.
- After re-wearing (the two precise recenters, run 4's fit) it is worse: RMS 1.99 and 1.73° against the current
  1.26 and 1.40°, and the right corners stay off. It doesn't fix the squeeze, and may follow the old wearing's shape
  more closely. Two recenters on one wearing are a small sample.

### G6. Second-order stage A (2026-12-07)
**Status:** implemented on `feature/gaze-fit`.
- Stage A gains `x², y², x²·y` (fields `x2`, `y2`, default 0) from 12 kept dots; fewer keep the four terms. Outliers
  are still judged on the four terms.
- They are fitted to where the four-term curves need each dot's corrected gaze, two rounds, not to the targets. Fitted
  to the targets (the "second order + curves" above), the squares also took a bend one axis has alone, differently
  per grid column: a synthetic y-only bend missed by 1.4° that the curve alone takes to below 0.5°.
- Past the kept dots' reach (`reach`, per axis) the squares hold, so the map goes on straight.
- `gaze_fit_eval` now compares the app's fit with the four-term one (`gaze_fit::fit_with(.., false)`).

| Run | LOO RMS 4-term / G6 | Check median 4-term / G6 | Half-way corners from 13 dots 4-term / G6 |
| --- | --- | --- | --- |
| 1 | 3.66 / 2.51 | 1.34 / 1.43 | 2.10 / 1.93 |
| 2 | 3.51 / 2.11 | 1.99 / 2.06 | 1.26 / 1.10 |
| 3 | 3.51 / 2.27 | 1.99 / 1.59 | 2.25 / 2.11 |
| 4 | 3.43 / 2.78 | 1.34 / 1.35 | 2.40 / 2.58 |
| Mean | 3.53 / 2.42 | | |

After re-wearing (run 4's fit, the two precise recenters): RMS 0.92 and 1.44° against the four-term 1.26 and 1.40°,
so G6 no longer does worse there than the four terms. Against the version fitted to the targets, this one gives up a
little on the check (runs 1 and 2 are 0.07-0.09° worse than the four terms, run 3 0.4° better) for passing the
y-only bend and holding up after re-wearing.

### G6 run 5: the first calibration with G6 live (2026-12-07)
Run 5 (`run-1796655025491`) with a precise recenter a minute later (`run-1796655136368`), same wearing:

| Measure | 4-term | G6 |
| --- | --- | --- |
| LOO RMS | 4.38 | 3.17 |
| Check median (the app showed 0.9°) | 0.74 | 0.92 |
| Half-way corners, fit on 13 | 2.37 | 2.86 |
| Precise recenter RMS | 1.64 | 2.16 |

- The check's 0.9° against the 1.3° of the last runs is the run, not G6: the four terms on the same dots give 0.74°.
- This run has no arc (top +0.17°, bottom +0.12°), which is what the second order took in runs 1-4.
- The right side is the weak part again: at (25.8°, 0) the fit misses by 3.6° in y and at (13.4°, -9°) by 2.9° in x,
  and the right dots keep fewer samples (38-44 of 48 against 48 on the left). The precise recenter's right corners
  miss by 2.6 and 3.6°. That points at the tracking looking right, not at the fit.
- Over all five runs, leave-one-out favours G6 every time (mean 2.57 vs 3.70°), but the held-out sets are even: check
  median sum 7.35 vs 7.40°, corners from 13 dots 10.58 vs 10.38°, the three precise recenters 4.52 vs 4.30°.

### Later
- **G6 follow-up:** collect precise recenters after re-wearing, to see whether the second order holds up there
  over more wearings than one.
- **Drift cause:** record frames during a calibration, to tell headset slip (option 2) from the model drifting.
