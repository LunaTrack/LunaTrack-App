# LunaTrack design system

This document covers how the UI looks and why, and the rules components follow. It describes code that exists: the tokens in `src/app.css`, the primitives in `src/lib/ui/`, and the shell in `src/lib/components/shell/`. `docs/frontend.md` covers state, data flow and the pages.

## 1. Concept: "moonlit instrument"

The palette comes from the logo, a lavender crescent with a gold star, and the indigo night around it. LunaTrack is a tool you look at while working, so the UI stays quiet:

- **Flat surfaces separated by tone, not by lines.** The page is `--night`, panels are `--dusk`, and raised or selected things are `--twilight`. Borders appear only where they carry meaning. One example is the rule above the destructive Pairing actions.
- **One level of depth (Flat 2.0), only for floating things.** The dock and dialogs use `--lift`. Nothing else casts a shadow.
- **Two accents, each with one job.** `--moon` (lavender) means *where you are*: the active tab, the selected card, the focus ring and selected segments. `--star` (gold) means *act*: the one primary button in a panel, and in M9 the calibration range handles. A panel never shows two gold buttons.
- **Boldness is spent in one place.** In M9 the live calibration bar is the signature element. Everything around it stays plain.

## 2. Tokens (`src/app.css`)

| Token | Value | Use |
|---|---|---|
| `--night` | `#1c1a2a` | app background, window background colour |
| `--dusk` | `#262436` | panels, cards, dialogs |
| `--twilight` / `--twilight-hi` | `#322f45` / `#3d3953` | raised controls, hover, selected card |
| `--void` | `#12111b` | camera letterbox, slider and bar bodies, gaze canvas |
| `--moon` / `--moon-soft` | `#cdc2da` / 15 % | selection and focus / selected backgrounds |
| `--star` / `--star-ink` | `#ecd9a6` / `#2a2234` | primary action background / its text |
| `--ink` / `--ink-dim` / `--ink-faint` | `#ece9f1` / `#a29eb3` / `#6f6b84` | text, secondary text, metadata |
| `--calib` / `--raw` | `#ffffff` / `#7c7990` | calibrated value (white) and raw filtered value (grey) in M9 |
| `--ok` / `--warn` / `--bad` | `#96cfb5` / `#e6b88d` / `#df95a3` | connected or running / busy or reconnecting / offline or error |
| `--info` | `#98b6dc` | a device that is there and ready (Available), and a connected session that is not capturing yet |

The colours are deliberately low in saturation (tuned after the first review), so long sessions stay calm. The UI is dark only. A light theme redefines these tokens; components never hard-code a colour.

## 3. Type

- **Gmarket Sans** (`--font-display`): page titles (`--fs-3xl`, Medium 500, tight −0.02em), panel and section headings, and the wordmark (Bold 700, splash only).
- **Pretendard Variable** (`--font-body`): everything else. Live numbers use the `num` class (tabular figures) so they do not jitter.
- Monospace (`--font-code`) is used only for raw data, such as the STATUS hex.
- The scale is a 1.25 ratio: `--fs-xs` 0.8, `--fs-sm` 0.9, `--fs-md` 1, `--fs-lg` 1.25, `--fs-xl` 1.5625, `--fs-2xl` 1.953 and `--fs-3xl` 2.441 rem.
- **Text size setting:** the root is `calc(14px * var(--font-scale))`, so every `rem` follows Settings → Appearance → Text size (85–130 %, in steps of 5). It is a stepper, not a slider: text that resizes under a dragged thumb moves the thumb away from the pointer. The value is stored by the backend in `ui_settings.json`.
- Copy is in sentence case. There are no all-caps labels and no eyebrow labels above headings.

## 4. Shape, spacing, motion

- **Radius encodes hierarchy:** panels use `--r-panel` (14 px), controls use `--r-control` (8 px), and pills, badges and the dock use `--r-pill`.
- **Spacing** is on a 4 px grid (`--s-1` … `--s-8`). All content keeps `--gutter` (32 px) from the window edge. The UI is left-aligned; only the splash is centred.
- **Motion:**
  - On startup, the logo fades in and the star glows once. This happens only when the splash shows at all.
  - A tab change is a 120 ms View Transitions crossfade.
  - Dialogs open with a 140 ms fade and scale.
  - Nothing else moves on its own.
  - The OS `prefers-reduced-motion` setting and Settings → Reduce motion (`data-reduce-motion` on `<html>`) both turn motion off.

## 5. Shell

- **Title bar:** the window is frameless (`decorations: false`). The title bar is a drag region that holds the logo and the page title, our own minimize, maximize and close buttons, and the status pill (on every page except Devices). The pill sits under the caption buttons, flush with the content's right edge. Close turns `--bad` on hover.
- **Status pill:** shows the device name, a state dot and the mean camera fps. Clicking it opens Devices.
- **Dock:** sits bottom-centre and floats over the page. Pages reserve `--dock-clearance` below their content (`Page.svelte`).
- **Window:** 1280×760 by default, with a minimum of 1024×640. It starts hidden and is shown once the UI settings have been applied, so it never flashes white or appears at the wrong text size. The backend shows it after 3 s as a fallback.

## 6. Primitives (`src/lib/ui/`)

The interactive primitives wrap **bits-ui** (headless, accessible) and style it with tokens:

| Component | Notes |
|---|---|
| `Button` | variants `primary` (gold), `secondary`, `quiet`, `danger`; `busy` overlays a spinner without changing the width, and only the caller's `disabled` dims it |
| `Switch` | checked track is `--moon` |
| `Slider` | single or range; slim `--void` track and `--moon` fill, inside a taller invisible grab zone with a larger thumb target |
| `NumberStepper` | − value + with a typed field; commits on a press, Enter or blur. A grid of button, value, button: the buttons are flush with the edge (the rounded outline clips their hover tint), number and unit are centred together with a real gap, and `width` lets steppers of one list share a width |
| `ConfirmButton` | quiet button that asks twice: the first click turns it into a warn-tone "Confirm reset" for 3 s, the second click acts; it relaxes on timeout, blur or Escape. No dialog. The two labels crossfade in one grid cell, so the width never changes |
| `Menu` | a button that opens a short list of options (bits-ui dropdown); used for the curve presets |
| `Segmented` | single-choice toggle group; options can be disabled |
| `Dialog` | `--lift`, blurred overlay, title, body and action snippets |
| `Collapsible` | rotating chevron; the content grows and shrinks to its measured height (`app.css`, driven by bits-ui's height variable) |
| `Field`, `TextInput` | label, hint and error layout |
| `Panel`, `Badge` | surface with an optional `aside` at the right end of its heading row (status badges sit there, as on device cards and the device panel); tone pill with a dot |

Icons come from `@lucide/svelte`.

## 7. Calibration components (`src/lib/components/calibration/`)

The calibration pages spend the boldness the concept promised (section 1) on one component, and keep everything around it plain. How the values are computed is in [`calibration.md`](calibration.md).

- **RangeBar (the signature component).** A pill-shaped void track (`--void`, about 1.1 rem high) with two separated lanes inside it and two handles.
  - The top lane (one part) is the value after the filter, in `--raw` at low strength so it barely shows. The lane below (two parts) is the final calibrated value in `--calib`. Both are pills with round ends. Where the white lane sticks out of the grey one, or falls short, is what calibration changed.
  - Signed bars fill from a faint centre line, unit bars from the left.
  - The handles are gold (`--star`) sign posts, about 1 rem wide and 1.4 rem tall, that stand on the track and point down at their value. They are drawn as SVG with a stroke in the fill colour, which rounds the corners. They set the simple-mode range ("sensitivity") and have a larger invisible hit area. Without handles the bar is a read-only meter.
  - Pointer handling is the component's own, not bits-ui's: pressing near a handle grabs it with the offset kept, so it never jumps; pressing the empty track moves the nearest handle there and goes on dragging. Handles cannot cross and stay one step (0.005) apart. Each handle is a `slider` with arrow keys (Shift for ten steps), Page keys, Home and End. The bar reports every step (`onInput`, previewed live) and the final value (`onCommit`).
  - A bubble with the handle's value appears above it on hover, focus or drag (100 ms fade and scale). Clicking it, or pressing Enter on the handle, turns it into a field: Enter or blur applies the value (clamped and ordered against the other handle), Escape cancels.
  - The readout has a fixed width, so the bar never resizes with the number.
  - The live lanes move every frame, so they only change custom properties (a clip) and never transition. Focus on a handle is shown by tone, not an outline.
- **ItemTile.** A link tile for one item: its Lucide icon (from the layout, `icons.ts`) in a `--moon-soft` rounded square, the name, a line of sides and axes joined with the conjunction of the locale, and status chips ("Graph fit", "L/R sync 40%", "Custom filter"). Hover lifts the tile tone and nudges the icon and the chevron. The title bar casts one soft shadow so it stays distinct from content below it.
- **GazeView.** A square canvas on `--void` with a faint crosshair and unit circle. The grey dot is the centered gaze, the white dot is the final gaze. It reads the newest snapshot on its own animation frame, not through reactive state.
- **Clamp zones.** Bars given the clamp hatch the white lane outside it with faint diagonal stripes (`--ink` at 30%, a repeated 6 px SVG tile used as a mask, because a repeating gradient rounds each stripe differently and their widths wobble), the range the final value cannot reach. The grey lane is not hatched, since the clamp limits the output only.
- **CopyPaste.** Two compact icon buttons next to a reset: copy (turns into a check for a moment) and paste. They use an in-memory, typed clipboard (`state/clipboard.svelte.ts`): a range pastes only into ranges and a curve only into curves, and only between axes of the same domain. The paste tooltip shows what would land. They sit on item rows, the advanced Sensitivity and Clamping headings, and the curve editor toolbar, where a pasted curve follows the editor's symmetry.
- **RangeChip.** A small dark pill showing a range as "−0.62 – 0.58". It sits at the end of the axis name on item rows and at the end of the Sensitivity and Clamping headings on the advanced page. Clicking it turns it into two fields; Enter or leaving both commits, Escape cancels, and typed ends are clamped and ordered.
- **CurveEditor.** The graph-mode editor: the curve is drawn from points Rust sampled, points are dragged or moved with arrow keys (Shift for bigger steps), and the live input and output are marked on it. The real output, the clamped curve, is the solid line; the curve through the points is drawn dashed in the same colour under it, so the dashes only show where the clamp cuts in. The live dot is this side's clamped output, without the L/R blend. On signed axes a Symmetric switch keeps the curve point-symmetric: the origin point is fixed and drawn faint, and every edit applies to a point and its mirror. Presets sit in a `Menu`.
- **LookAroundOverlay.** The one full-window moment of the app. While a look-around job runs, the window is covered by a calm overlay with the countdown and a Cancel button, and the rest of the app is inert. It ends by itself when the job ends. Nothing else in the UI takes over the window.

## 8. Copy and i18n

- Every visible string is a Paraglide message (`messages/en.json`, imported as `m.key()`). Keys are sorted. Korean (`messages/ko.json`) is deferred, and a test keeps its keys a subset of English.
- The locale comes from the UI settings through a custom strategy (`src/lib/i18n.ts`). Messages are not reactive, so the layout re-renders under `{#key locale}`.
- Write for the user:
  - "Search again", not "Probe".
  - Buttons name their result: "Forget device", "Pair".
  - Errors say what happened and what to do next.

## 9. Reviewing the UI without a device

`pnpm dev`, then open `http://localhost:1420/` in a browser. Outside Tauri, a dev-only mock backend (`src/lib/mock/`) serves three devices, a running session and synthetic camera frames. The query strings `?mock=empty`, `?mock=fail` and `?mock=slow` show the empty, failed and slow startup states. Production builds do not include the mock.
