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
