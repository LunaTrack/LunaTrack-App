# Calibration (M9)

This document describes how LunaTrack turns raw tracker values into calibrated ones: the pipeline, the filters, the layout file, the saved calibration, the runtime and the commands. It is checked against [`crates/calib/`](../crates/calib), [`src-tauri/src/calibration.rs`](../src-tauri/src/calibration.rs) and the calibration commands in [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs). The pages and components are in [`frontend.md`](frontend.md) and [`design.md`](design.md).

## 1. Purpose and pipeline

A tracker reports raw numbers, and every face is different. Calibration makes the numbers fit the person: where "straight ahead" is, how far an eye really moves, how hard to smooth the noise. Rust does every calculation. The UI only edits parameters and draws what Rust sends.

Each axis of each side (for example gaze `x` of the left eye) runs through the same stages:

```text
raw ──► (gaze fit) ──► minus center ──► map ──► filter ──► L/R sync ──► clamp ──► final
 │                                                │                                  │
 input rate                                       engine rate                drives the avatar
                                                  (default 60 Hz)
```

| Stage | What it does |
| --- | --- |
| Raw | The newest sample from the source. It arrives at the input rate, which is independent of the engine rate. |
| Gaze fit | Gaze only, with a fit from the VR dot calibration: corrects the eye's raw `(x, y)` together, `u = c0·x + c1·y + c2·x·y + c3`, plus `q0·x² + q1·y² + q2·x²·y`, per axis on the normalized raw gaze (section 5.3, VR dot calibration). It needs both axes, so it runs on the frame before the axes split; a frame with one axis uses the other's previous sample. The outputs show `raw` (the source's) and `corrected`. |
| Lid stage | Eyelids only, with a lid model from the gaze look-around: moves the raw lid for the open level at the eye's gaze (section 5.3, eyelid open level by gaze). |
| Widen | The eyelid's derived `widen` axis takes the openness' moved sample and turns how far it opens past the open level into 0..1 (section 5.3, eye widen). It has no map, curve or calibration of its own. |
| Minus center | Subtracts `center`. Only axes with `centerable: true` have a center; others pass through. |
| Map | Turns the centered value into the output domain, by the side's mode (below). Center and map run when a sample arrives, with the calibration of that moment, so the filter gets each sample at its own time. A calibration edit reaches the samples after it, and the filter glides over. |
| Filter | Smooths the mapped value (section 2). It works in output units (gaze in ±1, lids in 0..1), so a strength means the same whatever the model's raw scale or the range. It is evaluated at the engine rate, so the output is smooth even when input is slower. |
| L/R sync | For items with `lrSync`, blends each side toward the mean of both sides by the item's sync amount (0 to 1): `value + (mean - value) * sync`, from the unclamped mapped values. |
| Clamp | Limits the result to the side's own `clamp`, `[lo, hi]`, in both modes. It is the last stage, so nothing (the blend included) can push the output out of its bounds. |

The two map modes:

- **Simple.** A linear map defined by `range = [lo, hi]`. For a unit axis the range maps to `[0, 1]`. For a signed axis it is two linear pieces: `centered / hi` above 0 and `centered / -lo` below 0. So 0 always stays 0, whatever the range is.
- **Graph.** A monotone cubic curve (Fritsch-Carlson) through user-placed points. The curve never overshoots between points, and it is flat beyond the first and last point. The engine caches the built curve and rebuilds it only when the points change.

### What the bars and dots show

Every stage is sent to the UI in the live snapshot as `raw`, `centered`, `mapped` (after the map, before the filter; the graph editor marks it on the curve, inside the clamp), `value` (after the filter) and `final` (after the blend and the clamp).

- **Range bar.** The bar has two separate lanes: a barely visible grey lane on top for the `raw` value and a white lane below, twice as high, for the `final` value. Signed bars fill from the centre line, unit bars from the left. The gold sign-shaped handles, pointing down at their value, are the editable range handles. The range is called "sensitivity" in the UI (the internal field is `range`): the centered span that maps to the whole output. Outside the clamp bounds the white lane is hatched with faint diagonal stripes, the part of the bar the final value cannot reach.
- **Gaze view.** The grey dot is the `centered` position (x and y), the white dot is the `final` position. The gap between them is what the map, clamp and sync did.

## 2. Filters

A filter implements the `AxisFilter` trait in [`crates/calib/src/filter/mod.rs`](../crates/calib/src/filter/mod.rs):

- `ingest(x, t)` records a raw sample that arrived at time `t`.
- `output(t)` returns the filtered value at time `t`.
- `reset()` forgets all state.

Input and evaluation are separate on purpose. The tracker may deliver 30 samples per second while the engine ticks 60 times per second.

### 2.1 Modes

| Mode | Effect |
| --- | --- |
| `inherit` | Uses the global default filter. Valid on axes only, never on the default itself. |
| `none` | Holds the last raw sample (`Hold`). |
| `smooth` | One Euro filter: strong smoothing at rest, less lag while moving fast. |
| `predict` | One Euro plus a lead: the output is pushed ahead along the current velocity to hide the lag. The lead is capped by `maxStep`. |

When an axis inherits and the global default changes, the engine rebuilds the filter and replays the newest raw sample into it, so the output does not jump to 0.

### 2.2 Filling the ticks between inputs

A classic One Euro filter moves only when a sample arrives, which makes a staircase when evaluated faster than the input. Here `ingest` only stores the newest sample and measures the speed between consecutive samples. `output` then moves the state toward the held sample by the real time since the previous evaluation. The speed is faded to zero between 0.1 s and 0.3 s after the last input, so the lead of `predict` does not keep running ahead of a source that stopped.

### 2.3 Tuning

A filter is tuned in one of two ways (`FilterTuning`):

- **Strength.** One slider, `value` from 0 (light) to 1 (heavy), that maps along a fixed curve to every parameter. For example the minimum cutoff goes log-spaced from 10 Hz down to 0.3 Hz, `beta` from 1 down to 0.3, and the lead from 0 to 50 ms. Axes with `fastFilter` in the layout (the eyelids) use a curve with twice the `beta` and a `dCutoff` of 3 Hz, so a blink gets through sooner. These values are estimates until they are tuned on recordings.
- **Custom.** A map of parameter id to value. Missing ids take their default, which is the value at strength 0.5. Values are clamped to the spec's range.

The parameters come from `param_specs(mode)`. Each `ParamSpec` has `id`, `labelKey` (an i18n key), `unit`, `min`, `max`, `step` and `default`.

| Parameter | Modes | Range | Default | Meaning |
| --- | --- | --- | --- | --- |
| `minCutoff` | smooth, predict | 0.05 to 20 Hz | 1.73 Hz | Smoothing at rest; lower is smoother. |
| `beta` | smooth, predict | 0 to 4 | 0.65 | How much speed (output units per second) raises the cutoff. |
| `dCutoff` | smooth, predict | 0.1 to 10 Hz | 1 Hz | Smoothing of the measured speed. |
| `leadMs` | predict | 0 to 100 ms | 25 ms | Look-ahead time. |
| `maxStep` | predict | 0 to 1 | 0.15 | Largest lead offset, in domain units. |

The "Fine tune" part of the UI (`FilterControls.svelte`) is generated from these specs. The `filter_param_specs` command returns the specs of `smooth` and `predict`, and the component draws one stepper or slider per spec. `resolve_filter_params` tells it what concrete values a strength means, so the user sees what the slider does. A filter without parameters (`none`) shows no Fine tune.

### 2.4 How to add a filter

Adding a filter, for example a Kalman filter, takes these steps.

1. Write the filter in a new file, such as `crates/calib/src/filter/kalman.rs`, implementing `AxisFilter` (`ingest`, `output`, `reset`). Keep it pure: no clock, no I/O. Time comes in as `t`.
2. In [`filter/mod.rs`](../crates/calib/src/filter/mod.rs), add `mod kalman;` and `pub use kalman::Kalman;`.
3. Add a variant to `FilterMode` (it serializes as camelCase, for example `kalman`).
4. In `strength_params`, add the new parameters and how a strength maps to them. Add a `spec(...)` arm for the new mode in `param_specs`. The spec's `labelKey` must exist in the messages.
5. Add an arm in `build` that makes the filter from `resolve_params(mode, tuning)`.
6. In `FilterSettings::normalized`, the custom values are clamped by looking up `param_specs(FilterMode::Predict)`, which is a superset of Smooth. If the new mode has parameters that Predict does not, search the specs of the new mode too.
7. Expose the specs: add a field to `FilterParamSpecs` in [`src-tauri/src/commands.rs`](../src-tauri/src/commands.rs) and fill it in `filter_param_specs`.
8. Frontend: add the mode to `FilterMode` and the field to `FilterParamSpecs` in [`src/lib/api/types.ts`](../src/lib/api/types.ts). Add a segment in the mode options and include the mode where `specs` is picked in `FilterControls.svelte`. Add the label message (`calib_filter_kalman`) and the `filter_param_*` messages to `messages/en.json`.
9. Mirror the specs in the browser mock, [`src/lib/mock/calibration.ts`](../src/lib/mock/calibration.ts).
10. Add tests in `crates/calib/tests/filter.rs` and `crates/calib/tests/params.rs`, then run the checks in `plan.md`.

The engine, the saved file and the settings pages need no change: they handle a filter only through `FilterSettings`.

## 3. Layout JSON

The layout says which groups, items, sides and axes exist and which tools the UI offers. The default is embedded in the binary from [`crates/calib/schema/default_layout.json`](../crates/calib/schema/default_layout.json). The browser mock imports the same file, so the two cannot drift apart.

### 3.1 Fields

Field names are camelCase. Unknown fields are ignored when the file is read.

**Layout**

| Field | Type | Default | Rule |
| --- | --- | --- | --- |
| `version` | number | none | Must be `1`. |
| `groups` | array of Group | `[]` | In display order. |

**Group**

| Field | Type | Default | Rule |
| --- | --- | --- | --- |
| `id` | string | none | Not empty; unique among groups. |
| `label` | string | none | An i18n key or plain text (section 3.2). |
| `items` | array of Item | `[]` | In display order. |

**Item**

| Field | Type | Default | Rule |
| --- | --- | --- | --- |
| `id` | string | none | Not empty; unique in the whole layout, because routes address an item by id alone. |
| `icon` | string | none | Optional name of a Lucide icon for the item tile. The UI knows `eye`, `eye-closed`, `move-horizontal`, `move-vertical`, `move-diagonal`, `smile` and `scan-face`; a missing or unknown name shows a neutral icon. The default layout uses `eye` (gaze), `eye-closed` (eyelid), `move-horizontal` (jaw sideways), `move-diagonal` (jaw forward) and `smile` (jaw opening). |
| `label` | string | none | i18n key or plain text. |
| `sides` | array of Side | `[]` | At least one. |
| `axes` | array of Axis | `[]` | At least one. Every side carries all of them. |
| `lrSync` | bool | `false` | Needs exactly 2 sides. |
| `gazeView` | bool | `false` | Needs signed axes with ids `x` and `y`. |
| `actions` | array of Action | `[]` | No duplicates. `recenter` and `autoCalibrate` with `lookAround` need at least one centerable axis. |
| `advanced` | bool | `false` | The item offers Advanced mode (map mode, filter, curve, clamp) for each side. |

**Side**

| Field | Type | Default | Rule |
| --- | --- | --- | --- |
| `id` | string | none | Not empty; unique among the item's sides. |
| `label` | string | none | i18n key or plain text. |

**Axis**

| Field | Type | Default | Rule |
| --- | --- | --- | --- |
| `id` | string | none | Not empty; unique among the item's axes. |
| `label` | string | none | i18n key or plain text. |
| `domain` | `"unit"` or `"signed"` | none | `unit` is `[0, 1]`, `signed` is `[-1, 1]`. Input and output share it. |
| `centerable` | bool | `false` | The axis has a center offset (gaze yes, eyelid no). |
| `fastFilter` | bool | `false` | The filter uses the fast strength curve (eyelids), so a blink is not smoothed away. |
| `derived` | bool | `false` | The engine works the axis out from the item's other axes instead of reading it from a model. Only a unit, non-centerable `widen` beside a non-derived `openness` on the item `eyelid` may be derived (the engine knows no other); anything else is rejected. A derived axis has no entry in `calibration.json` and is left out of the JSON when false. |

**Action**

| Value | Meaning |
| --- | --- |
| `{ "kind": "recenter" }` | Sets the center to where the user looks after a countdown. |
| `{ "kind": "autoCalibrate", "method": "lookAround" }` | Measures center and range while the user looks around. |
| `{ "kind": "autoCalibrate", "method": "eyelid" }` | Guided: keep the eyes open, close them, then open them wide. The range is the closed level to the open median, and the wide median is the side's wide level (section 5.3). Unit axes only, derived ones left out. |
| `{ "kind": "autoCalibrate", "method": "expression" }` | Make the expression a few times for 8 s. Unit axes get p2 to p98. Signed axes get a symmetric range, because a capture that moved one way would saturate the other. |

A broken layout reports the culprit with a path such as `groups[0].items[2].axes: at least one axis is required`.

### 3.2 Labels

A `label` is either an i18n message key (such as `calib_item_gaze`) or plain text. The UI looks the label up in the messages and shows the text as written when there is no such key (`layoutLabel` in [`src/lib/calibration/labels.ts`](../src/lib/calibration/labels.ts)). So a user-edited layout can name things freely without touching the messages.

### 3.3 Override file and fallback

The file `calibration_layout.json` in the app config directory (the state directory, next to `calibration.json`) replaces the embedded layout.

- Missing file: the embedded layout is used, silently.
- Unreadable file, invalid JSON or a rule broken: the embedded layout is used and a warning is returned with the layout (`LayoutInfo.warning`). The Calibration page shows it in a banner, and the warning is also logged. The bad file is left untouched.
- Actions the engine cannot run are listed in `LayoutInfo.unavailableActions`, and the UI disables those buttons.
- A valid file that lacks axes tracking provides is used, and also gets a warning, because the engine ignores values for axes its layout doesn't have. The list of tracked axes is the registry in `crates/tracking/src/axes.rs`.

The layout is read once at startup. Restart the app after editing the file.

### 3.4 How to add an item

Say you want an ear wiggle item with a left and a right side. Add it to a group in `calibration_layout.json`. Copy the whole embedded layout first, because the override replaces it.

```json
{
  "id": "ear_wiggle",
  "label": "Ear wiggle",
  "sides": [
    { "id": "left", "label": "Left" },
    { "id": "right", "label": "Right" }
  ],
  "axes": [{ "id": "amount", "label": "Amount", "domain": "unit" }],
  "lrSync": true,
  "advanced": true
}
```

Because the labels are plain text here, no message is needed. To ship the item in the default layout instead, put it in `default_layout.json`, use keys such as `calib_item_ear_wiggle`, and add them to `messages/en.json`. A test checks that every key in the embedded layout has a message, because a missing one would show as raw text.

A new item needs nothing else to appear and calibrate:

- The saved calibration is filled in with defaults for it on the next load (section 4).
- The synthetic source produces data for every axis of the layout (section 5.3, eyelid open level by gaze).
- The list row and the item page, in both modes, are built from the layout.
- Saved entries of an item that was removed from the layout are kept, so editing the layout never destroys saved data.

For tracking to drive it, its axes also need rows in the registry (`crates/tracking/src/axes.rs`), which say where each raw value comes from and which OSC address it goes to. Until then the item shows as having no data, except on the synthetic source.

Run `cargo test -p calib -p tracking` after changing the embedded file: tests check that it is valid and that it matches the registry in both directions.

## 4. `calibration.json`

The user's calibration lives in `calibration.json` in the state directory. It is written as pretty JSON, atomically: a temporary file is written first and then renamed, so a crash cannot leave half a file.

### 4.1 Shape

```text
{
  "version": 1,
  "global": { engineRateHz, filterDefaults, recenterDelaySec, autoCalibrateSec },
  "items": {
    "<item id>": {
      "lrSync": 0.0,
      "sides": {
        "<side id>": {
          "mode": "simple" | "graph",
          "lidByGaze": { up, down?, upSquared, side, downReach? },   // gaze sides only, optional
          "wide": 0.66,                           // eyelid sides only, optional: the raw wide level
          "openCeiling": 0.6,                     // eyelid sides only, optional: a relaxed open eye's raw p95
          "gazeFit": { mean, scale, x: [c0..c3], y: [c0..c3], rmsDeg, dotsUsed, dotsTotal },   // gaze sides only, optional
          "axes": {
            "<axis id>": { filter, center, range: [lo, hi], curve: [{x, y}, ...], clamp: [lo, hi], symmetric }
          }
        }
      }
    }
  }
}
```

Every struct accepts missing fields and fills them with defaults, so an old or hand-written file still loads. The default axis is the identity: `center` 0, `range` and `clamp` the whole domain, a straight two-point `curve`, and the filter `inherit`. `symmetric` defaults to true on signed axes and false on unit axes.

### 4.2 Global settings

| Setting | Range | Default |
| --- | --- | --- |
| `engineRateHz` | 15 to 240 | 60 |
| `filterDefaults` | a filter that is not `inherit` | smooth, strength 0.5 |
| `recenterDelaySec` | 1 to 15 | 5 |
| `autoCalibrateSec` | 10 to 120 | 20 |

### 4.3 Normalisation

Every load and every edit normalises the whole calibration, and the normalised result is what is stored and returned.

- A value that is not a finite number is replaced by its default. Out-of-range values are clamped.
- A swapped pair (`range`, `clamp`) is put in order.
- On a signed axis with `symmetric` set, the curve is made point-symmetric through the origin (`f(-x) = -f(x)`): its right half is kept and mirrored, with a point at (0, 0) between. A curve with nothing right of 0 mirrors its left half. The graph editor applies the same rule while editing, so a point and its mirror move, appear and disappear together and the origin stays fixed.
- Signed `range`: the low end is clamped to `[-2, -0.01]` and the high end to `[0.01, 2]`. Zero always stays inside, so the piecewise map keeps 0 at 0. Centered values can exceed 1, hence the 2.
- Unit `range`: the ends are at least 0.01 apart, inside `[-1, 1]` and `[.., 1]`.
- `center` is clamped to the domain. `clamp` is clamped to the domain.
- Curve points: non-finite points are dropped, the rest are clamped to the domain, sorted by x and thinned so neighbours are at least 0.01 apart. Fewer than two points give the straight line. Running it twice changes nothing.
- Strength is clamped to 0..1. Custom filter values are clamped to their specs.
- `lrSync` is clamped to 0..1.
- Missing items, sides and axes of the layout are added with defaults, and everything the layout knows is normalised for its domain. A derived axis gets no entry, and a stored one is dropped.
- A `wide` level that is not a finite number is dropped. `eye.widenDeadZone` is clamped to 0..0.8.
- Entries the layout does not mention are kept. They are only repaired (non-finite values, ordering), never dropped.

### 4.4 Corrupt files

A missing file gives the defaults. A file that cannot be read or parsed is renamed to `calibration.json.corrupt` (an older `.corrupt` file is overwritten) and the defaults take over, so the next save cannot destroy the evidence. If the rename fails too, the defaults are still used and a warning is logged.

With no state directory (the client failed to start) everything stays in memory and nothing is written. A failed save keeps the edit in memory and the command reports the error, like the UI settings.

## 5. Runtime

### 5.1 The engine thread

`CalibrationService::spawn` starts one thread that owns the `Runtime`: the `Engine`, both sources and the job stepping. It never blocks exit and lives for the whole process. The thread runs on two deadlines:

- the next source sample: every 1/120 s on the tracking source, which only hands over what's ready, or at the synthetic rate (30 Hz by default, set by `set_sim_tracker_rate`, 5 to 120 Hz, not saved);
- the next engine tick, at `engineRateHz` (60 Hz by default, set in Settings).

If a tick runs late, the missed ticks are skipped instead of run in a burst. The longest sleep is 50 ms, so a rate change takes effect quickly even at a slow rate. Time `t` is in seconds since the service was created. The engine and every filter take `t` as an argument, so tests drive them with an injected clock.

The service itself is plain shared state behind a mutex. Commands and tests use it with no async runtime.

`RawSource::drain` hands over everything new, each frame with its own time, because when a source is polled says nothing about when its data was captured. `RawSource::active` says which axes the source provides right now.

The source is tracking by default. `set_input_source` switches it, and Settings > Developer has the switch. The choice isn't saved, so generated motion can't reach an avatar by surprise after a restart. Switching clears every filter, because the values of one source mean nothing to the other.

### Axes without data

An axis the source doesn't provide is inactive, and `AxisOutput.active` says so. One Euro would otherwise hold its last value forever, and a never-fed axis would read 0.

- Samples for an inactive axis are ignored, so it keeps the values it had.
- The L/R blend leaves out an item's axis when either side is inactive, so a missing eye can't drag the live one.
- Jobs skip inactive axes. A job with one side still alive calibrates that side and leaves the other as it was. With no samples at all it fails with "no samples received".
- An axis that comes back starts from a clean filter, so it doesn't glide in from an old value. `Engine::reset_item` and `Engine::reset_all` do the same on request.
- The UI doesn't show the values of an inactive axis as live, says that there is no data, and disables Auto calibrate and Recenter when no side has data.

### 5.2 Live snapshots

The UI watches one item at a time with `watch_calibration`. On every engine tick the runtime sends a `LiveSnapshot` over a Tauri `Channel`:

- `item`: the watched item;
- `sides`: for each side, its axes with `raw`, `centered`, `mapped`, `value`, `final` and `active`;
- `job`: the running job (of any item, so the UI can disable its buttons);
- `jobResult`: the job that just ended, only in snapshots of the job's own item;
- `inputSource`: `tracking` or `simulated`, for the "Simulated input" badge.

Only the watched item is sent. A new `watch_calibration` replaces the old watcher, and a failed send to an old channel cannot clear a newer watcher. The page store keeps the newest snapshot and publishes it once per animation frame, so the canvas loops read the latest one without causing renders.

### The preview stream

The avatar preview under the item list has a subscriber slot of its own, so it runs beside the item watcher. `subscribe_preview` returns the value names once, which are the OSC address names without the leading `/`. After that the runtime sends a `PreviewFrame` over the channel, at most 30 times a second:

- `values`: one number per name, in the same order, or null while the axis is inactive or its value is not finite.

The names and values come from the axis registry through [`preview.rs`](../crates/tracking/src/preview.rs), so they are laid out like the OSC output: a two-way face axis that OSC splits into two addresses is split here too. The one difference is an address that OSC sends only the negative side of (the brow), which keeps its signed value, because the preview shows what was tracked. The values are final ones, after calibration and filters. Watching the preview never changes what the app sends.

A new subscription replaces the old one, and a failed send to an old channel cannot clear a newer subscriber. `docs/preview/PLAN.md` has the mapping from names to the avatar, and `docs/frontend.md` the view.

### 5.3 Jobs

One job runs at a time. A job is started on an item for a kind, and the item must offer the matching action in the layout (the VR calibrations in section 5.3 start their jobs without one). Jobs read the `raw` values of the item's centerable axes on every tick. A gaze recenter puts each tick's raw pair through the gaze fit of the calibration it started from, so it moves the center under that fit (also inside a sequence, where the fit is the one the steps before found). They are unfiltered, and the fits use means, medians and percentiles, which the noise doesn't move much.

A job of several steps (`eyelid`, `gazeAuto`) waits before each of them until the user has read what it asks for and confirms it (`confirm_calibration_step`, or the trigger in the headset). While it waits its status has `waiting: true`, `phase` and `stage` name the step about to begin, the times stand still, and nothing is measured. A confirmation within 0.5 s of the wait (`MIN_READ_SEC`) is ignored, so the one press that confirmed a step can't confirm the next.

| Kind | Duration | Result |
| --- | --- | --- |
| `recenter` | `recenterDelaySec`. The phase is `countdown`, then `recording` for the last 1 s. | `center` becomes the median of the raw value over the last 1 s, which a blink or a glance inside the window doesn't move. On a gaze axis it is moved further, so that the value reads, through the side's map, where that eye looks straight ahead: in VR each eye's angle to a dot 2 m in front, otherwise 0. A dot fit's curves don't pass through 0, so the mean alone would leave the gaze off by what the curve gives at 0 (seen as a steady 2 to 4° to the lower left). Skips inactive axes. Fails with "no samples received" if there were none on any axis. |
| `lookAround` | `autoCalibrateSec`, always `recording`. | `center` is the median. `range` is the 2nd and 98th percentile minus the center. Fails with "not enough samples" below 10 samples, or "not enough movement on side/axis" when the spread is under 0.05. On the gaze item it also learns each eye's lid model (section 5.3, eyelid open level by gaze), and drops a side's dot fit, putting that side back in Simple mode, since it measured the raw gaze. |
| `gazeDots` | Until the last dot's capture ends; `recording` inside a capture window, `countdown` between. VR only. | Per eye, a gaze fit and a graph map (section 5.3, VR dot calibration). An eye without samples keeps its calibration; the job fails only when no eye could be fitted, saying why per eye. |
| `eyelid` | Three steps of 5 s, each confirmed first: `keepOpen`, `closeEyes` and `openWide`. | Per side, the first 1.5 s of each step don't count: the lid still moves. The range is the closed level to the median of the open window, with center 0. The closed level is the median of the 2 s after the closed window's settle only: a closed eye reads higher at first and settles lower over seconds, and a blink looks like the first part. Fails with "not enough samples" below 5 samples in the open or closed window, or "the eye didn't seem to close" when open is less than 0.03 above closed or closed is above 0.6 of open (a missed closure). The open window's 95th percentile is the side's `openCeiling`, how high a relaxed open eye reads. The wide window's median is the side's `wide` level when it is at least 1.05 times open; otherwise `wide` is cleared and the result carries a note (`notes`) that the eye didn't seem to open wide, without failing. |
| `preciseRecenter` | Like `gazeDots`, with five dots (straight ahead and the four half-way corners); VR only. | Per eye, the center moves by the mean miss of the dots through the fit and map the calibration has: each axis's center becomes the mean of the corrected gaze minus the value that reads the dot's target. The fit, the curves and the range stay. An eye with fewer than 3 usable dots keeps its center and the result says so; fails if no eye moved. The dots are saved as the run's `recenter` list. |
| `gazeCheck` | Like `gazeDots`; VR only, the last step of `gazeAuto`. | Changes nothing but each eye's `gazeCheck` (section 5.3, VR dot calibration). Never fails. |
| `gazeAuto` | The gaze's Auto calibrate, VR only: recenter (2 s), look-around (`autoCalibrateSec`), dots and check, each confirmed first. No recenter follows the dots: they have just measured straight ahead. The status carries `stage: { kind, index, count }` and the phase of the running step; `remainingMs` counts to the end of the whole sequence, without the waits. | Each step starts from what the one before found; the result is applied once, at the end, with one undo snapshot. A failing step fails the whole sequence and changes nothing. The look-around's lid samples join the dots' when the lid model is fitted; its center and range, and the recenter's center, are replaced by the dots' fit, which leaves the center at 0. |

When a job succeeds:

- The item's old calibration is kept as its undo snapshot, with the edits made while the job ran.
- What the job changed goes into the item as it is now (`Job::merge_into`), so edits made while it ran stay. Where an edit and the job changed the same value, the job wins. A new range brings its center along, and a new dot fit brings the mode, center, range and curves of its side.
- The new calibration is normalised and saved.
- The outcome (`ok`, `message`) stays in the snapshots of that item for 1 s, so a UI cannot miss it.
- The frontend fetches the calibration once per successful result.

A failed job changes nothing. `cancel_calibration_job` drops the running job without changing anything. Resetting the item or one of its sides, or undoing its last job, also ends the job running on it. `undo_calibration_job` restores the item to its calibration before the last job. Any edit of the item (axis, mode, sync, reset) drops its undo snapshot.

The automatic jobs are the one full-window moment of the UI: `AutoCalibrateOverlay` covers the window while one runs, with a countdown and Cancel (Escape also cancels). While a job waits it shows the step's title, its instructions in large text and Start (Enter and Space work too) instead of the countdown; for a job in the headset it adds that the trigger does the same. In the eyelid job a beep marks the start and the end of each step, since closed eyes can't read the screen. With SteamVR connected, the eyelids' Auto calibrate runs in the headset (`docs/vr.md`), with the same steps on the page. A success with a note shows "Calibrated, but" and the note under the item's actions.

On the calibration page a derived axis (the widen) shows a read-only meter of the value it sends, with no range, copy or reset; Advanced leaves it out. Its two settings are in Settings, eye group: "Eye widen" and "Widen dead zone" (0 to 80%).

#### Eyelid open level by gaze

The upper lid rides on the eye, so an open eye looking down reads lower than one looking ahead, and with one fixed open level it looks half closed. Each eye can have a lid model, `lidByGaze` on its side of the gaze item (it is in the gaze's units, so it lives and resets with the gaze):

`open(g) = open · (1 + up·gy⁺ + down·gy⁻ + upSquared·gy² + side·gx)`

with `gy⁺ = max(gy, 0)` and `gy⁻ = min(gy, 0)`, after `gy` is raised to `downReach` when it is below it. The lid drops about twice as fast looking down as it rises looking up (LEAP: about 0.22 up and 0.52 down per unit), so each half has its own slope. Below `downReach`, the lowest gaze the fit saw, the open level stays flat: a relaxed lid barely drops further there while the gaze reading keeps going, so stretching the slope would read a relaxed eye as wide. A model saved before the split has no `down` (the `up` slope serves both halves) and no `downReach` (no flat part).

where `open` is the eyelid range's upper end (the eyelid job's open median, taken looking ahead) and `g` is the eye's gaze as the model reads it: the corrected gaze after the center and the Simple-mode range, but before any Graph curve and clamp, so ±1 over the calibrated range and straight on beyond it, up to ±1.5. A curve flattens at its ends, but the lid keeps following the eye, so the model must see how far the eye really turned (`lid::model_gaze`). Applying it, the engine moves each raw lid `a` to `closed + (a − closed) · (open − closed) / (open(g) − closed)` before the map, so the map's `[closed, open]` range holds at every gaze. The divisor is floored at 0.3 of `open − closed` (`lid::rescale`): where `open(g)` drops to the closed level (a missed closure in the eyelid job, or a strong down correction) it would otherwise blow up and flip the lid to closed. `centered` shows the moved value and `raw` the model's own.

- **Which gaze.** A closing lid hides the pupil, so the engine keeps a held gaze per eye, moved 30% toward each new gaze sample, and only while that eye's lid (this frame's, when it has one) is at least 0.6 open. The vertical part comes from the more open eye, since both eyes look up and down together. Looking far down, a relaxed lid drops under 0.6 and hides the pupil (the gaze reading then scatters while the lid stays put), so the eye keeps the last gaze it trusted: the correction reaches about the lowest calibration dot, and a relaxed eye looking further down reads partly closed rather than being stretched open by a gaze it can't trust.
- **Learning.** During a gaze look-around the job keeps each eye's raw lid with its raw gaze on every tick. At the end, the gaze is read as above with the new gaze calibration, samples under 60% of the median lid count as blinks and go, and `lid = c0 + c1·gy⁺ + c2·gy⁻ + c3·gx` is fitted by least squares with a light ridge (0.001 per sample) on c1..c3. Samples are weighted so each 0.25-wide band of vertical gaze weighs the same (at most 5 times a sample's own weight), so the few samples looking down aren't drowned by the many straight ahead. The model is `c / c0` with `upSquared` 0, `up` within ±0.6, `down` within ±0.8 and `side` within ±0.3, and the open level held between 0.3 and 2 times the level ahead; `downReach` is the gaze 2% of the samples lie below (at most 0). Fewer than 30 open samples give no model. An eye with samples gets the new model or none, since an old one would be in the old gaze units.
- **Without a model** the open level is constant, as before.

These limits and thresholds are estimates until they are tuned on recordings.

#### Eye widen

VRCFaceTracking reads openness with open at 1 and a separate EyeWide, so the eyelid has a derived `widen` axis: how far the lid opens past its open level. Each openness sample goes to its side's widen too, as its ratio to the open level at the eye's gaze, `a / open(g)` (section 5.3, eyelid open level by gaze), so looking up doesn't read as widening and an eye held wide looking down still widens. A ratio doesn't depend on the closed level, which the openness' rescale pivots on, so a narrow or wrong range doesn't magnify it. The ratio goes through the openness' filter (whatever its map mode), and then the widen is `smoothstep(lo, wide)` of it, with `lo = 1 + deadZone · (wide − 1)`, where `wide` is the side's measured wide level over `open` (the openness range's upper end), or 1.15 without one (or with one below 1.05 times open). `lo` is raised to the side's `openCeiling` over `open` (how high a relaxed open eye read in the eyelid job), whatever the dead zone, and `wide` is then at least `lo + 0.03`. Both ends move up by `0.08 · max(0, r − 0.25)` at the eye's held gaze distance `r` (the lid model's gaze, as in section 5.3): the model misses more away from the middle, which read as widen in the corners. The step comes after the filter, so noise at the dead zone's end averages out instead of adding up to widen. It is clamped to 0..1; left/right sync blends it like the openness. It is active exactly when its openness is, and a source's own widen sample is ignored. The openness is unchanged and still ends at 1.

`eye.widen` (default off, until it is detected in a more reliable way) switches it; off, it stays 0. `eye.widenDeadZone` (default 0.25, 0 to 0.8) is the share of the open-to-wide span that gives no widen yet, so an open eye's small moves don't flicker it. Both apply to both eyes.

#### VR dot calibration

The look-around maps the range it saw to ±1, which can't undo a camera that sees the eye from below and to the side: there x and y mix, flip and bend. The dot calibration shows 17 dots at known angles (±25° by ±18°, half of that on the axes, and the four half-way corners) in the headset (`docs/vr.md`) and fits, per eye:

- **Targets.** Each eye's angle to the dot at 2 m, from SteamVR's eye positions, over `eye.gazeFullScaleDeg` (default 30, 10 to 60): the output units, +x right, +y up.
- **Samples.** Raw gaze while the ring is closed on a dot (its capture window). Ticks whose raw lid is under 60% of the eye's median lid are blinks and go. Per dot, samples outside 1.5 IQR of either axis go, and the median is kept; a dot needs 5 samples.
- **Stage A** (`gazeFit`): `u = c0·x + c1·y + c2·x·y + c3` per axis (`x`, `y`), on the raw gaze moved by its mean and divided by its spread, by least squares with a small ridge (more on the cross term). While the worst dot misses by more than 2.5 times the RMS and 2°, it is dropped and the four-term fit runs again, down to 8 dots. Fewer than 8 dots, or an eye that didn't move, fails that eye.
- **Second-order terms** (`x2`, `y2`): with 12 or more kept dots, stage A also gets `x², y², x²·y`, which take a gain that changes across the field and rows that bend with x, which a per-axis curve can't. They are fitted to where the curves need each dot's corrected gaze, not to the targets, so a bend that one axis has alone stays with its curve; two rounds of curves then stage A. The squares see the gaze held inside how far the dots reached (`reach`), so past the dots the correction goes on straight. A fit saved without these fields loads with them at 0 and works as before.
- **Stage B**: per axis, the dots are grouped by target (rows and columns), each group's median stage-A output is paired with its target, neighbours are pooled until they rise, and the ends carry on to ±1. That is the side's graph curve, with `symmetric` off and the side in Graph mode, so the user can still edit it. Fewer than 3 groups leave the straight line.
- The axes get `center` 0 and `range` ±1, so Simple mode runs on stage A alone. A later recenter moves only the center. The lid model is learned again from the open ticks, with the gaze through stage A (the curves don't apply to it). `rmsDeg`, `dotsUsed` and `dotsTotal` report how well the dots land; the calibration page shows them.

Without a fit the gaze is as before. Changing the full scale doesn't refit; run Auto calibrate again.

- **Check** (`gazeCheck`). Right after the dots, five dots at random places measure the finished calibration. Each dot's median raw gaze, taken as for the fit, goes through the side's whole calibration: the correction, the center, the map and the clamp, without the filter. Its miss is the distance to the target times the full scale. Each eye stores `medianDeg`, `maxDeg` and the `dots` (`target`, `got`, in output units). An eye with fewer than 3 usable dots gets no check. A new dot fit or a gaze look-around drops the check, since it measured another calibration. The calibration page shows it under the fit line, and the headset shows it after the run (`docs/vr.md`).
- **Run records** (`gaze-runs/run-<ms>.json` in the state folder, `calib::GazeRun`). A dots or check job, the auto sequence, a precise recenter, or a recenter that knows where each eye looks (Fast recenter in VR, and the auto sequence's first step) ends with a record of what it measured. The service writes it as a new file, never overwriting one, named after the run's start (Unix milliseconds), only while **Keep gaze runs** is on in the Developer section (`saveGazeRuns` in the UI settings, off by default, and only with developer mode on). Per eye: each dot's, check dot's, precise recenter dot's (`recenter`) and fast recenter dot's (`fastRecenter`, over the 1 s the median reads) `target`, median `raw` gaze (missing when too few samples were left), `iqr` per axis, `samples` and `kept` counts and median raw `lid`, in the order shown; plus the `fit`, `curves` and `center` the run left. The auto sequence adds its start time, the eye `model` and the SteamVR `eyePositions`. Nothing in the app reads them: `cargo run -p calib --example gaze_fit_eval -- <file or folder>` compares fits on them (training and leave-one-out misses, the 13 dots against all 17, the check dots, and how the misses bend along the outer rows and follow the lid).

The gaze's Auto calibrate is this sequence and needs SteamVR; it runs in either page mode and switches the item to Advanced when it succeeds, since the graph fit is only shown there. The other items' Auto calibrate stays a Simple-mode action. The gaze's Recenter button is called Fast recenter while SteamVR is connected and runs the VR recenter (2 s), and runs the desktop countdown otherwise. Precise recenter, VR only, runs `preciseRecenter`. The gaze page groups its actions: Calibrate (Auto calibrate, Undo), Center (the recenters, Reset center) and, in VR, Check and view (Preview in VR, Show the check in VR); a row wraps whole groups.

### 5.4 Stats

`get_calibration_stats` returns the mean and longest tick duration over the last second, in microseconds, the configured engine and source rates, and the chosen source. The duration is measured before the snapshot is sent, so a slow webview does not look like a slow engine. Settings > Developer shows these figures. They are the basis for deciding whether the engine needs more threads (section 7).

### 5.5 The synthetic source

`SynthSource` (in `crates/calib/src/source.rs`) produces raw data for working without hardware. It is deterministic: the same seed gives the same motion, and the app uses a fixed seed.

- Centerable signed axes act like a gaze: fixations and quick saccades, with a constant bias and a range that is too small, so recentering and look-around visibly help.
- Other signed axes wander slowly.
- Unit axes of two-sided items blink, with shared blinks and a small fixed difference per side.

It works for any layout, and the UI marks the page with a "Simulated input" badge. `IdleSource` provides nothing and marks every axis inactive; it stands in for tracking until the models are connected.

## 6. Commands

All are registered in [`src-tauri/src/lib.rs`](../src-tauri/src/lib.rs) and wrapped in [`src/lib/api/commands.ts`](../src/lib/api/commands.ts). A rejection is a plain string.

| Command | Arguments | Returns |
| --- | --- | --- |
| `get_calibration_layout` | none | `LayoutInfo`: `layout`, `warning` (or null), `unavailableActions`. |
| `get_calibration` | none | The whole `Calibration`, complete for the layout. |
| `edit_calibration` | `edit: CalibrationEdit`, `persist` (optional, default `true`) | The whole normalised `Calibration`. The edit stays in memory even if saving fails. With `persist: false` the change is applied but the file is not written; the UI sends the frames of a drag this way and saves the last one normally. |
| `filter_param_specs` | none | `{ smooth, predict }`: lists of `ParamSpec`. |
| `resolve_filter_params` | `mode`, `tuning`, `fast` (optional, the eyelid curve) | Map of parameter id to value. |
| `sample_curve` | `points`, `domain`, `n` | `n` evenly spaced points of the monotone curve (points normalised first; `n` clamped to 2..1024). |
| `curve_presets` | `domain` | The presets (linear, easeIn, easeOut, easeInOut). |
| `watch_calibration` | `item`, `channel` | Nothing. Snapshots arrive on the channel. Replaces any earlier watcher. |
| `unwatch_calibration` | none | Nothing. Succeeds when nobody watches. |
| `subscribe_preview` | `channel` | The value names. `PreviewFrame`s arrive on the channel (section 5, the preview stream). Replaces any earlier subscriber. |
| `unsubscribe_preview` | none | Nothing. Succeeds when nobody receives them. |
| `start_calibration_job` | `item`, `kind` | Nothing. Fails if another job runs, the item does not offer it, or the engine cannot run it. |
| `confirm_calibration_step` | none | Nothing. Begins the step the running job waits with; without one nothing happens. |
| `cancel_calibration_job` | none | Nothing. Also takes down a VR calibration's show. |
| `start_vr_calibration` | `kind`: `recenter`, `preciseRecenter`, `auto` or `eyelid`; `text` (`auto` and `eyelid` only): what the headset says before each step (`docs/vr.md`) | Nothing. Starts the gaze's fast or precise recenter or its `gazeAuto` sequence, or the eyelid job (marked `vr`), with the show in the headset. Fails if SteamVR isn't connected, another job runs, or the texts don't match the steps. |
| `show_vr_check` | `texts`: a drawn line for the left and the right eye, or null | Nothing. Shows the stored check of each eye in the headset for 6 s. Fails without a check or without SteamVR. |
| `set_vr_preview` | `on` | `VrStatus`. Turns the VR preview of the live gaze on or off (`docs/vr.md`). |
| `undo_calibration_job` | `item` | The restored `Calibration`. |
| `set_sim_tracker_rate` | `hz` | Nothing. Clamped to 5..120. |
| `set_input_source` | `source` | Nothing. `tracking` or `simulated`, not saved. |
| `get_calibration_stats` | none | `CalibrationStats`. |

`CalibrationEdit` is tagged by `kind`:

| `kind` | Fields | Effect |
| --- | --- | --- |
| `axis` | `item`, `side`, `axis`, `params` | Replaces the parameters of one axis. |
| `mode` | `item`, `side`, `mode` | Switches simple or graph for one side. |
| `lrSync` | `item`, `value` | Sets the blend. The item must have `lrSync`. |
| `global` | `global` | Replaces the engine-wide settings. |
| `resetSide` | `item`, `side` | Back to defaults for one side. |
| `resetItem` | `item` | Back to defaults for the whole item. |
| `resetAxis` | `item`, `side`, `axis` | Back to defaults for one axis of one side. |
| `resetCenter` | `item` | Sets the center to 0 on every centerable axis of every side of the item. |

Edits that name an unknown item, side or axis are rejected before anything changes.

## 7. Deferred

- Passive blink capture for the eyelid range, between guided runs.
- More filters: Kalman, moving average (section 2.4 describes the steps).
- Multithreading the engine, only after the figures in section 5.4 show a need.
- An OpenVR guide app.
- Output to other programs (OSC, VRCFT).
- Profiles.
- A JSON Schema for the layout file, so editors can check it.

## 8. Eye post-processing

After L/R sync, a stage works on the two gazes and lids together. The plan is in
`real-tracking/EYE_POSTPROCESS_PLAN.md`.

- **One eye closing** follows the open eye's gaze plus the left/right difference learned while both
  were open. **Both closed** holds the last gaze. An inactive lid counts as open.
- **Gaze mode** (`eye.gazeMode` in `calibration.json`): independent, fused (the mean) or dominant.
- **Divergence clamp** (`eye.divergenceClamp`), in independent mode only: no turning outward, a cap
  on turning in, and a cap on the vertical gap (both 0.1 by default). +x is assumed to look to the user's right.
- **Gaze has no L/R sync**, whatever a layout says.
- **Eye widen** (`eye.widen`, `eye.widenDeadZone`): section 5.3, eye widen.
- **Max divergence** (`maxDivergence` per item with L/R sync): sync lets go at once when the sides
  differ by more than the value, and comes back over about 0.2 s.

With a NEXT model, the lid is `eyelid * (1 - squeeze)`, so a strong squint reads as more closed.
Lid calibrations made before that were cleared once.

The thresholds are guesses until real captures exist.
