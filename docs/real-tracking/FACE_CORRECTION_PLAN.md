# Face correction plan (on hold since 2026-12-25; F0 and F1 done, no app code)

A small model per user that corrects a few chosen outputs of the face model. The face model itself never changes.

**Where it stands:** the correction works on recordings, fitted as a personal last layer (see F1 results). The user put it
on hold: cheek puff is the only expression that needs it, a one-sided puff is rare, and Babble may fix it upstream.

**When to pick it up:** when an expression turns up, for this user or another, that a range can't fix: it reads almost
zero, or gets mixed up with another one. Start at F2. If Babble has released a new face model by then, check first
whether it still has the problem.

## Why

- Babble's 240 px face model (2026-12-25) is close to perfect in the user's live check, so it needs no fine-tuning. One
  gap is left: puffing **one** cheek is barely detected.
- The model has a separate output per cheek, and the app passes each on unchanged. But the two outputs move as one: in a
  recording, one-sided puffs read under 0.02 while a two-sided puff reads 0.93 on both (see F1 results).
- So a lower range can't fix it. The value that would have to be stretched is almost zero.
- The camera's view isn't the cause. The puffed cheek is plain to see in the recording, the previous Babble model reads
  it from the same frames, and no other crop made the new model see it. A longer arm wouldn't fix this either.

## Idea

The face model's last layer turns 1280 numbers that describe the picture (its features) into the outputs, with a row of
weights per output. The user picks the few outputs that don't work well and records the matching expressions. A fit
then changes only the weights that lead to those outputs:

```text
corrected = sigmoid(logit(output) + weights · normalized features + offset)
```

- Outputs that weren't picked keep the model's value, bit for bit.
- A penalty pulls the change toward zero, so without evidence it changes nothing.
- It runs in the app: no Python and no GPU training.
- The corrected value enters the calibration engine as the raw value. Filter, range, curve and sync work as before.

### Checked already (2026-12-25)

| Question | Result |
|---|---|
| Can the app read the features? | Yes. Appending about 65 bytes to the file **in memory** declares them as a second output. The 45 outputs stay identical, for both the 224 and the 240 model. |
| What does it cost? | Nothing measurable on one CPU thread (21.0 ms with and without). DirectML isn't measured yet. |
| How long is a fit? | Under a second for about 500 frames, in PyTorch on the CPU. |
| Do the features show one cheek? | Yes, also after putting the headset back on. Talking stays under 1% false puffs with the form above. |

## Decisions

| Topic | Proposal | State |
|---|---|---|
| Which outputs | Only the few the user picks. The design isn't tied to cheek puff. | agreed |
| Input | The 1280 features. The 45 outputs alone gave more false puffs. | settled by F1 |
| Fit | A personal last layer (logistic regression from the model's own value), not a value added to the output. | settled by F1 |
| What to record | Rest, half strength, full strength, similar expressions, and some talking. | proposed |
| Range after correcting | A corrected output is on a new scale: 0 at rest, 1 at the full pose. Turning the correction on sets that item's range to 0..1; turning it off brings the old range back. | **user to confirm** |
| Accepting a fit | Two takes, with the headset taken off in between. A fit is offered only if it beats the plain model on the take it didn't see. | proposed |
| What is stored | Features only: no pictures, but a new Babble model needs a new recording. Or a few pictures as well: refitted without one, but face pictures stay on the PC. | **user to decide** |
| Name in the UI | "Correction" | **user to confirm** |

## Steps

Stop after each one for review. Commit only when asked.

### F0. Plan (this file)

### F1. Proof on recordings, before any app code
Work offline on developer-mode recordings of the face camera, outside the repository.

- **Recordings:** rest, one cheek, rest, the other cheek, rest, both cheeks. A second file after taking the headset
  off and on. Then smile, pucker, open jaw, tongue out and half a minute of talking, to look for false puffs.
- **Compare:** the plain model; a fit on the 45 outputs; a fit on the 1280 features; and the previous Babble model's
  cheek puff outputs, used as they are.
- **Score** only on a round or file the fit didn't see. Neighbouring frames are nearly the same, so splitting by frame
  would look far too good.

| Measure | Goal |
|---|---|
| One-sided puff, the puffed cheek (median) | at least 0.7 |
| One-sided puff, the other cheek (median) | at most 0.3 |
| Two-sided puff, the weaker cheek (median) | at least 0.7 |
| Frames with a false puff over 0.2, in every other pose and in talking | under 2% |

**Gate:** go on only if the features reach the goals on a file from another wearing. If they only do so within one
wearing, the fit learns the headset's position. If the 45 outputs do as well, use those and skip F2. If the previous
model does as well, running it only for cheek puff may be the simpler answer: nothing to record or fit, but a second
model run per frame. Decide before F2.

#### F1 results (2026-12-25, one person, 30 fps)

Three recordings: puffs (27 s); puffs again after taking the headset off and on (30 s); and in that second wearing rest,
smile, pout, open jaw and tongue out, then 32 s of talking (65 s in all). The crop also changed slightly in between.

**The models as they are.** Medians of the held poses, left / right cheek:

| | Left puffed | Right puffed | Both puffed |
|---|---|---|---|
| New model (240 px), wearing 1 | 0.00 / 0.00 | 0.00 / 0.01 | 0.93 / 0.93 |
| New model, wearing 2 | 0.00 / 0.00 | 0.00 / 0.00 | 0.95 / 0.90 |
| Previous model (224 px), wearing 1 | 0.82 / 0.04 | 0.14 / 0.70 | 0.88 / 0.82 |
| Previous model, wearing 2 | 0.80 / 0.04 | 0.13 / 0.65 | 0.85 / 0.84 |

- **One output in practice:** while either is active, the new model's two cheeks correlate at 0.99.
- **Crop:** 189 crops (scale 0.7 to 1.5, shifted by 30 px, turned by 10°) on one frame per side. The best reached 0.01 for
  the left cheek and 0.12 for the right.

**First comparison: a value added to the output.** The two fits here are ridge regressions whose result is added to the
model's finished value. Puffs are scored on a wearing the fit or range didn't see. Talking was never in a fit here:

| | Goal | Previous model + range | Fit, 1280 features | Fit, 45 outputs |
|---|---|---|---|---|
| Puffed cheek, lower of the medians | at least 0.7 | 0.84 | 0.79 | 0.77 |
| Other cheek, higher of the medians | at most 0.3 | 0.01 | 0.06 | 0.04 |
| Both puffed, lower of the medians | at least 0.7 | 0.99 | 1.00 | 1.00 |
| Talking, frames over 0.2 | under 2% | **0%** | 2.5 to 4.0% | 6 to 24% |
| Talking, highest value | | 0.18 | 0.40 | 1.00 |

- **Fits:** penalty 0.01, puffs of one wearing plus the held poses of the third recording. Those poses share the second
  wearing, so the score on it is slightly kind. A stronger penalty (0.1) brings talking under 2% but the puffed cheek
  down to 0.44, so no penalty reaches both goals.
- **Counterexamples decide it.** Without the pout among them, every pout frame read as a puff: about 0.3 with the features
  and 1.0 with the 45 outputs. With half of the talking in the fit, the other half came down to 1.0 to 1.9%.
- **The previous model without a range** stays under 0.08 in smile, pout, open jaw and tongue out, and reaches 0.26 once
  in talking.
- **Changed pictures:** brightness from 35 to 130%, 15 px shifts, 10% in size and 8° of roll. The previous model's puffed
  cheek stays at 0.64 to 0.74 before the range. It holds up as well as the fits do.

**A personal last layer.** The face model's own last step is `sigmoid(weights · features + offset)`. This fit changes those
weights for one user, instead of adding to the finished value. It's the form to build:

```text
corrected = sigmoid(model's own logit + weights · normalized features + offset)
```

Same recordings and same splits, with a penalty of 1e-5 to 1e-4 (on the 1280 features):

| Fitted on | Puffed cheek (medians) | Other cheek | Pout, over 0.2 | Talking, over 0.2 |
|---|---|---|---|---|
| Puffs of wearing 1 only | 0.88 to 0.98 | 0.01 | 0% | 0.4% |
| Puffs of wearing 1, held poses | 0.83 to 0.98 | 0.01 | in the fit | 0 to 0.4% |
| Puffs of wearing 2, held poses | 0.98 to 0.99 | 0.07 | in the fit | 0.4 to 0.6% |

- **Why it's better:** at rest and in talking the model's logit is near -9, so a small wrong push changes nothing.
- **The fit:** features normalized to mean 0 and deviation 1, then divided by the square root of 1280; every pose weighs the
  same; targets 0.01 and 0.99; cross-entropy plus penalty times the squared weights (a hundredth of that on the offset).
  A stronger penalty (1e-3) lowers the puffed cheek to 0.53, so F3 has to choose it with care.
- **One output at a time is safe.** The last layer is a single layer: 1280 features to 44 values, a sigmoid, then a fixed
  table that makes the 45 outputs. 34 outputs have one row of weights to themselves. Funnel is the mean of four rows,
  and pucker, roll upper and roll lower of two each. No row feeds two outputs, so changing one output's rows leaves
  the others alone. Seven tongue shapes have no weights at all and always read 0.
- **In-between values come out, but roughly.** On a straight line in the features from rest to a one-sided puff, 25, 50 and
  75% of the way read about 0.07, 0.3 and 0.7: rising steadily, in an S shape. As a harder test, jaw open was learned
  again from rest and the full pose alone, without the model's own weights. While talking it followed the model's
  own value only loosely (correlation 0.57). So a half-strength pose should be recorded too.

**Why the model misses one cheek.** The last layer is linear, so its score can be split exactly by where in the picture it
comes from. From rest (-9) to a two-sided puff (+2.5), `CheekPuffLeft` gains about 11.5: +6 from its own half of the
picture and +5.5 from the **other** half. The same holds for `CheekPuffRight`. With one cheek puffed, its own half still
gives about +3, the other half mostly takes some away, and the score stays far below zero. So the features do hold each
side, and the last layer adds both sides up for each output. It can't do otherwise: the features are averaged over
the whole picture before it, which drops the place.

**Tried and dropped: each cheek looks at its own half.** No fitting is needed for this one. For the two cheek puff outputs
only, the features are averaged over the picture's half with that cheek. Babble's weights stay as they are, and one
number is added to both scores (+5.4, chosen on wearing 1). The other 43 outputs are identical. It fits in the ONNX
file, so the app needs no change.

| | Left puffed | Right puffed | Both puffed | Other poses and talking, over 0.2 |
|---|---|---|---|---|
| Wearing 2, not used for the number | 0.92 / 0.00 | 0.00 / 0.82 | 1.00 / 1.00 | 0 to 0.6%, pout 4.8% |

- **It holds** for mirrored pictures, brightness from 50 to 130%, 8° of roll and 15 px up or down.
- **The face has to be centred.** 15 px sideways gives 10 to 23% false puffs, 30 px nearly always one.
- **What rules it out: the mouth moved sideways without a puff** (wearing 3, 2026-12-26 recording, see below). Moving the
  mouth right reads as a left puff of 0.76, over 0.2 in every frame. No other number helps: once the sideways mouth is
  mostly gone (+2.5), real puffs are down to 0.19 to 0.62.
- **The number's margin is small.** Chosen on wearing 2 instead (+6.2), 36% of the pout frames read as a puff.

**Weights fitted on one person don't show anything about others.** The user's weights found 6 to 38% of the puffs of 24
rendered people. But those pictures are a poor test: the unchanged model hardly reads even their two-sided puffs (0.06),
and skin, light and angle differ from the real camera. The own-half fix does read them (0.94 to 0.99 for one cheek), but a
rendered face at rest already gives 0.15. Only recordings of other people can settle this.

**The mouth moved sideways, for real** (2026-12-26, a third wearing: mouth, jaw, puff and smile, each to one side at a
time). Medians of the wrongly read cheek, and of the puffed cheek in the same recording:

| | Mouth left, read as right puff | Mouth right, read as left puff | Real puff, left / right |
|---|---|---|---|
| New model as it is | 0.00 | 0.00 | 0.00 / 0.00 |
| Own half, +5.4 | 0.26 | 0.76 | 0.97 / 0.94 |
| Previous model | 0.01 | 0.19 (up to 0.42) | 0.79 / 0.75 |
| Personal last layer, no sideways mouth in the fit | 0.34 to 0.57 | 0.79 to 0.95 | 0.99 to 1.00 / 0.98 |
| Personal last layer, first half of each sideways hold in the fit | 0.01 | 0.01 to 0.02 | 0.90 to 0.91 / 0.96 to 0.98 |

- **The features do tell the two apart** on this face; the model's own cheek weights don't. So a personal fit works, but only
  with the sideways mouth among its counterexamples.
- **How far this was unseen:** no fit in the table saw a puff of wearing 3. The last row's fit did see its sideways mouth, and is
  scored on the second half of the same hold, which is kind to it. A sideways mouth from an unseen wearing is untested.
- **The other way round,** fitted on wearing 3 and the third recording, the puffed cheek reads 0.76 to 0.99 on wearings 1 and 2, the
  other cheek at most 0.09, and 0 to 0.2% of the talking is over 0.2.
- **Jaw to one side and one-sided smiles** stay at 0.18 or below with the own-half fix, and at 0.11 or below in the last row.

**What the second model costs,** measured with the `bench` example on a file that holds both models:

| | New model alone | Both |
|---|---|---|
| GPU (DirectML), median | 3.3 ms | 4.8 ms |
| CPU, 1 thread | 24 ms | 45 ms: too slow for 30 fps |
| CPU, 2 threads | 13 ms | 32 ms: at the limit for 30 fps |

**Not shown:** other people, a true pucker, puffing while talking, and a sideways mouth from an unseen wearing.

#### Options after F1 (not taken, see the top)
1. **A combined model file, no app code.** One ONNX file takes the 224 px picture, enlarges it for the new model, and
   answers with the new model's outputs, except cheek puff, which comes from the previous model. The app's face model
   type already accepts it. In a test build cheek puff matched the previous model exactly and the rest matched the new
   one within 0.000001.
2. **Live check by the user** with that file, on the GPU.
3. **Only if others should have it:** an app option that takes cheek puff from a second imported face model. The combined
   file contains both Babble models, so it falls under their licence and can't come with the app.

### F2. Read the features (on hold, like all steps below)
- `model_check.rs`: find the feature tensor, the first input of the graph's only `Gemm`. Its name differs per model, so it
  is read from the file. A file without exactly one such node loads as before, without correction.
- `runtime.rs`: append the output's declaration to the bytes in memory, and return the second output from a run. The file
  on disk isn't touched.
- `face.rs`: request it, and check its length on every run.
- Test graphs in `scripts/gen_test_models.py`: a face-shaped one with a `Gemm`, and one with two.
- Measure DirectML with and without the features.
- The model's own logit needs no third output: it is `ln(p / (1 - p))` of the finished value. That is exact for outputs with
  one row of weights. For the four averaged ones, and for the 224 px model, whose outputs aren't sigmoids, it is untested.

### F3. The fit
- New `crates/tracking/src/correction.rs`, with no I/O: samples in, weights out, and applying them to one frame.
- About 10 frames a second per held pose were enough in F1. The fit is iterative (Newton steps). With fewer frames than
  features, each step solves a system only as large as the number of frames, so a small Cholesky solver of our own
  does it and no dependency is added.
- Every pose weighs the same, whatever its number of frames. Half-strength poses have a target of 0.5.
- The penalty's strength is chosen by leaving one take out at a time.
- Non-finite features or weights turn the correction off for that frame, never the tracking.
- An example like `replay_eval` that runs a face recording through model and correction and prints the F1 table, so the
  Rust fit can be checked against the F1 numbers.

### F4. Capture and storage
- **Guided capture:** per pose a 2 s lead-in that isn't used, then a 3 s hold. Poses for cheek puff: rest, then
  left, right and both at half and full strength; then the mouth moved to each side, smile, pucker, open jaw and a little
  talking as counterexamples, where the model's own value is the target. The sideways mouth is a must (see F1 results).
- **Storage:** one file per take in the state folder, with the model's SHA-256, the camera's crop and capture settings,
  the features, the outputs and the labels, and pictures if the user decides so. The fit's weights go in a file of their own.
- **When it applies:** only for the same model file. A changed crop or view keeps it on, and says that a new take would
  help.
- **Commands:** start and cancel a take, delete takes, fit, turn on and off. The capture replaces no calibration job;
  one of the two runs at a time.

### F5. UI
- On an item that supports it: an action beside auto-calibrate, a switch, the number of takes, and the score of the plain
  model next to the corrected one.
- The capture uses the auto-calibrate overlay's countdown and prompts. A SteamVR version can follow later.
- After the first take: "take the headset off, put it on again, and record once more".
- A fit that isn't better on the unseen take says so, and stays off.

### F6. Live check and docs
- The user compares correction on and off, on the preview avatar and in VRChat.
- `docs/tracking.md` gets a section on it.

## Risks

- **Headset position.** The features change with the fit on the face. Hence the second take, and a score from it.
- **One person so far.** Every number here is from one face, one camera and three wearings.
- **False puffs while talking.** One wrong puff is more noticeable than a missed one, so the counterexamples weigh in, and
  the goal for false puffs is strict.
- **A new face model** has other features. The old correction can't carry over. Without stored pictures, the takes
  have to be recorded again.
- **Licences.** Babble's model is under a non-commercial licence, and changed versions must keep it. The app ships no
  weights, features or fits, and the declared output exists only in memory on the user's PC. The Baballonia fork with a
  personal adapter is under the same licence: its idea is fine to know, its code must not be copied.

## Checks

- `cargo fmt`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, and `pnpm check` from F4 on.
- With no correction, a face recording gives the same values as before F2.
