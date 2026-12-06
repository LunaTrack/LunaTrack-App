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
