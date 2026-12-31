# LunaTrack design system

This document covers how the UI looks and why, and the rules components follow. It describes code that exists: the tokens in `src/app.css` and `src/palettes.css`, the primitives in `src/lib/ui/`, and the shell in `src/lib/components/shell/`. `docs/frontend.md` covers state, data flow and the pages.

## 1. Concept: "moonlit instrument"

The default palette comes from the logo, a lavender crescent with a gold star, and the indigo night around it. LunaTrack is a tool you look at while working, so the UI stays quiet:

- **Surfaces separated by tone; sections inside a panel by a line.** The page is `--night`, panels are `--dusk`, and raised or selected things are `--twilight`. The title strip and the rail are `--void`. Inside a panel, sections are split by a 1 px `--twilight-hi` line (`Separator`).
- **One level of depth (Flat 2.0), only for floating things.** Toasts, dialogs, menus and dropdowns use `--lift`. Nothing else casts a shadow.
- **Two accents, each with one job.** `--moon` (lavender) means *where you are*: the active rail row, the selected card or list row, the focus ring and selected segments. `--star` (gold) means *act*: the one primary button in a panel, the reminder to apply before saving, and in M9 the calibration range handles. A panel never shows two gold buttons. In the tutorial gold is the button that goes on, and what goes back or cancels stays grey.
- **Boldness is spent in one place.** In M9 the live calibration bar is the signature element. Everything around it stays plain.

## 2. Tokens (`src/palettes.css`, `src/app.css`)

The colours are in `src/palettes.css`, one block per palette; everything else is in `src/app.css`. The values below are LunaTrack's own palette, the default.

| Token | Value | Use |
|---|---|---|
| `--night` | `#1c1a2a` | app background, window background colour |
| `--dusk` | `#262436` | panels, cards, dialogs |
| `--twilight` / `--twilight-hi` | `#322f45` / `#3d3953` | raised controls, hover, selected card |
| `--void` | `#12111b` | camera letterbox, slider and bar bodies, gaze canvas |
| `--moon` / `--moon-soft` | `#cdc2da` / 15 % | selection and focus / selected backgrounds |
| `--star` / `--star-ink` | `#ecd9a6` / `#2a2234` | primary action background / its text |
| `--star-deep` | as `--star` | gold as text, a thin line or a handle; darker than `--star` in a light palette |
| `--hover-tint` | white | mixed into a colour under the pointer; black in a light palette |
| `--ink` / `--ink-dim` / `--ink-faint` | `#ece9f1` / `#a29eb3` / `#6f6b84` | text, secondary text, metadata |
| `--calib` / `--raw` | `#ffffff` / `#7c7990` | calibrated value (white) and raw filtered value (grey) in M9 |
| `--ok` / `--warn` / `--bad` | `#96cfb5` / `#e6b88d` / `#df95a3` | connected or running / busy or reconnecting / offline or error |
| `--info` | `#98b6dc` | a device that is there and ready (Available), and a connected session that is not capturing yet |
| `--tour-*` | near black, white | the tutorial's darkened page and the words on it; the same in every palette (section 8) |
| `--eye-white` / `--eye-dark` | `#f1eef6` / `#12111b` | the eye in the drawings, the same in every palette |

The colours are deliberately low in saturation (tuned after the first review), so long sessions stay calm. Components never hard-code a colour.

### Palettes

Settings → Appearance offers LunaTrack, Catppuccin Mocha and Macchiato, Gruvbox Dark, and two light ones, Catppuccin Latte and Rosé Pine Dawn. The choice is `palette` in `ui_settings.json`, and `SettingsStore.apply` puts it on `<html>` as `data-palette` and gives the native window the same background.

- **The colours are the published ones** of each project, credited in `static/licenses/color-palettes.txt`. The light palettes' accents and greys are too pale to read as text (2 to 3:1), so some are mixed with the palette's own text colour; a comment in `palettes.css` gives the original and the share. Rosé Pine has no green, only teals, so Dawn's `--ok` is Latte's green.
- **Any element can carry `data-palette`**, and only that part is drawn in it. The previews in Settings use this. So do the camera pictures: the landmarks, the crop lines and the labels over a picture are made for a dark one, so under a light palette they take the dark palette that `picture` names in `src/lib/palettes.ts`.
- **The logo** is pale, so a light palette shows `LunaColoredBg.svg`, which brings its own night (`logoOf`).
- **The headset** keeps the default palette's colours (`docs/vr.md`).
- **To add one:** a block in `src/palettes.css`, with its id in the light rule too if it is light, an entry in `src/lib/palettes.ts`, its id in `SUPPORTED_PALETTES` in `src-tauri/src/settings.rs`, and its credit. `palettes.test.ts` checks that no token is missing that text and marks have enough contrast, and that the status colours are far enough apart.

## 3. Type

- **Gmarket Sans** (`--font-display`): headings (Medium 500, tight −0.02em), and the app's name in the title strip and on the splash (Bold 700). A page has no title row of its own: the rail says where you are.
- **Pretendard Variable** (`--font-body`): everything else. Live numbers use the `num` class (tabular figures) so they do not jitter.
- Monospace (`--font-code`) is used only for raw data.
- The scale is a 1.25 ratio: `--fs-xs` 0.8, `--fs-sm` 0.9, `--fs-md` 1, `--fs-lg` 1.25, `--fs-xl` 1.5625, `--fs-2xl` 1.953 and `--fs-3xl` 2.441 rem.
- **Text size setting:** the root is `calc(14px * var(--font-scale))`, so every `rem` follows Settings → Appearance → Text size (85–130 %, in steps of 5). It is a stepper, not a slider: text that resizes under a dragged thumb moves the thumb away from the pointer. The value is stored by the backend in `ui_settings.json`.
- Copy is in sentence case. There are no all-caps labels and no eyebrow labels above headings.

## 4. Shape, spacing, motion

- **Radius encodes hierarchy:** panels use `--r-panel` (14 px), controls use `--r-control` (8 px), and pills, badges and the version capsule use `--r-pill`.
- **Spacing** is on a 4 px grid (`--s-1` … `--s-8`). The UI is left-aligned; only the splash and a curve with its tools under it are centred.
- **Responsive by container, not by window.** A pane's width is the user's as much as the window's, because every divider can be dragged. So a layout that adapts asks a container query about the room it really has: `SettingRow`, the axes of Advanced mode (`AdvancedPane`, `AxisPanel`, `CurveEditor`) and `RawRegForm`. Prefer a few fixed arrangements to content that wraps wherever it happens to.
- **Motion:**
  - Three times cover nearly everything: `--t-quick` (140 ms) for what answers the pointer, `--t-mid` (240 ms) for a control that changes, `--t-slow` (380 ms) for content that comes in. All use `--ease`.
  - On startup, the logo fades in and the star glows once. This happens only when the splash shows at all.
  - A page change is a 120 ms View Transitions crossfade, and no longer, since the page takes no presses meanwhile. The parts of the new page then rise 12 px into place, one 35 ms after the other (`.arrive` in `app.css`). So do the parts of another settings section, calibration item or device tab.
  - The mark of the chosen item slides to the next one in the rail, the lists, `Tabs` and `Segmented` (`ui/glide.ts`; `[data-glide]` in `app.css` draws it).
  - A row that comes or goes opens and closes in height, so what is below it glides (`transition:reveal` in `motion.ts`). It takes a flex column: a grid keeps the gap of an empty row. In a `SettingGroup` it is wrapped in a `.setting`, so its line goes with it.
  - Buttons give way a little under the pointer. Dialogs rise in over 260 ms; menus, dropdowns and popovers unfold from their control in 180 ms. All of them leave faster than they come.
  - Another palette or language crossfades the whole window in 320 ms (`crossfade`).
  - What follows a pointer or live data never transitions: a drag, a slider's thumb, the lanes of the range bar.
  - The tutorial moves more, since it has to show movements (section 8).
  - Nothing else moves on its own.
  - The OS `prefers-reduced-motion` setting and Settings → Reduce motion (`data-reduce-motion` on `<html>`) both turn motion off. The style sheet does it for CSS; Svelte's own transitions ask `motionMs`.

## 5. Shell

- **Title strip** (`TitleBar`): the window is frameless (`decorations: false`). A 36 px `--void` drag region with the logo, the name, the `VersionCapsule`, and our own minimize, maximize and close buttons. Close turns `--bad` on hover.
- **Version capsule:** a pill with the app's version, green as long as no newer one is known. When GitHub has a newer release it is a gold button with an update icon, which opens the release page.
- **Rail** (`Rail`): the four pages as 44 px rows of icon and label, the active one in `--moon-soft`, with the session card at the bottom. It is 184 px by default and 148 to 280 px when dragged. Dragging it below 108 px collapses it to 64 px, icons only, and dragging back or a double click on the handle expands it. There is no collapse button.
- **Session card** (`SessionCard`): device name, state dot and text, fps, ping, and Start or Stop and Restart, so capture can be controlled from every page. Its link opens the device in use. Collapsed, it becomes a vertical capsule of the dot and round buttons.
- **Panes** (`SplitPane`): rail, then a list column where the page has one, then the detail. Every divider is a 7 px drag handle with arrow keys, a double click brings the default size back, and each pane's size is remembered in the UI settings (`paneSizes`). A remembered size is clamped to today's limits when read.
- **Toasts** (`Toaster`): a stack at the bottom right, above the tutorial's row of icons while that is there, for failures of a passing action (`Action.runToast`). News leaves by itself after 5 s, but not under the pointer; an error stays until it is closed. What lasts, such as taken over, reconnecting or encryption refused, stays on the page.
- **What covers the window:** the first run and the device setup guide cover everything below the title strip, so the window can still be moved and closed. What they cover is `inert`.
- **Stacking**, from the bottom: toasts 30, setup guide 32, first run 33, dialogs 40, menus and dropdowns 50, the tutorial's highlight and screens 54, its row of icons 55, dialogs opened from the tutorial (`top`) 56, the automatic calibration 60, splash 100.
- **Window:** 1440×810 by default, with a minimum of 1400×640. It starts hidden and is shown once the UI settings have been applied, so it never flashes white or appears at the wrong text size. The backend shows it after 3 s as a fallback.

## 6. Primitives (`src/lib/ui/`)

The interactive primitives wrap **bits-ui** (headless, accessible) and style it with tokens:

| Component | Notes |
|---|---|
| `Button` | variants `primary` (gold), `secondary`, `quiet`, `danger`; `size="lg"` is for the large screens of the tutorial and the first run, as on `Segmented`; `busy` overlays a spinner without changing the width, and only the caller's `disabled` dims it |
| `Switch` | checked track is `--moon` |
| `Slider` | single or range; slim `--void` track and `--moon` fill, inside a taller invisible grab zone with a larger thumb target |
| `ValueSlider` | a `Slider` with an exact value field beside it, wide enough for its longest value plus 1ch. Numeric sliders use this one, not the bare `Slider`. In the field, the up and down keys step the value |
| `NumberStepper` | − value + with a typed field; commits on a press, Enter or blur. A held button steps on and commits once, on release (`hold.ts`). A grid of 36, 72 and 36 px, so steppers of one list line up; `width` lets a list share a wider one. The buttons are flush with the edge (the rounded outline clips their hover tint). A number without a unit is centred, so numbers of different ranges share a column; with a unit it sits against it, with a real gap |
| `numberField` (`field.ts`) | what every field for a number shares: entering it selects the number, and Escape drops what was typed without closing the dialog around it |
| `ConfirmButton` | a button that asks first, for every delete and reset: it keeps its text and its size, and a bubble with a tail opens at it with the question, Cancel and the button that goes ahead (`danger`, or `tone="primary"` where nothing is lost). Cancel has the focus. A press outside or Escape closes only the bubble. `compact` shows only the icon; `size="md"` matches the default `Button` beside it. The question is a whole sentence, so it never goes on the button itself |
| `ConfirmBubble` | the bubble alone, around a button of the caller's own; without a question the button acts at once, as Save does unless the Wi-Fi band changed |
| `IconButton` | a square button with a tooltip and an accessible name; copy, paste and reset are these, never text |
| `Menu` | a button that opens a short list of actions (bits-ui dropdown); used for the curve presets |
| `Select` | a dropdown that holds a value; choices with more than a few options use it, such as the filter mode |
| `Segmented` | single-choice toggle group; options can be disabled |
| `Tabs` | the tabs of the Devices detail |
| `Separator` | the 1 px line between the sections of a panel |
| `SplitPane`, `Splitter` | two panes and the drag handle between them (pointer, arrow keys, double click, optional collapse), with `resizeTo` in `splitter.ts` holding the limits |
| `Toaster` | the toast stack; the store is `state/toast.svelte.ts` |
| `Dialog` | `--lift`, blurred overlay, title, body and action snippets; `top` puts it over the tutorial |
| `Collapsible` | rotating chevron at either end (`chevron`); the content grows and shrinks to its measured height (`app.css`, driven by bits-ui's height variable) |
| `Field`, `TextInput` | label, hint and error layout |
| `Panel`, `Badge` | surface with an optional `aside` at the right end of its heading row (status badges sit there, as on device cards and the device panel); tone pill with a dot |

Icons come from `@lucide/svelte`.

## 7. Calibration components (`src/lib/components/calibration/`)

The calibration pages spend the boldness the concept promised (section 1) on one component, and keep everything around it plain. How the values are computed is in [`calibration.md`](calibration.md).

- **RangeBar (the signature component).** A pill-shaped void track (`--void`, about 1.1 rem high) with two separated lanes inside it and two handles.
  - The top lane (one part) is the value after the filter, in `--raw` at low strength so it barely shows. The lane below (two parts) is the final calibrated value in `--calib`. Both are pills with round ends. Where the white lane sticks out of the grey one, or falls short, is what calibration changed.
  - Signed bars fill from a faint centre line, unit bars from the left.
  - The handles are gold (`--star-deep`) sign posts, about 1 rem wide and 1.4 rem tall, that stand on the track and point down at their value. They are drawn as SVG with a stroke in the fill colour, which rounds the corners. They set the simple-mode range ("sensitivity") and have a larger invisible hit area. Without handles the bar is a read-only meter.
  - Pointer handling is the component's own, not bits-ui's: pressing near a handle grabs it with the offset kept, so it never jumps; pressing the empty track moves the nearest handle there and goes on dragging. Handles cannot cross and stay one step (0.005) apart. Each handle is a `slider` with arrow keys (Shift for ten steps), Page keys, Home and End. The bar reports every step (`onInput`, previewed live) and the final value (`onCommit`).
  - A bubble with the handle's value appears above it on hover, focus or drag (100 ms fade and scale). Clicking it, or pressing Enter on the handle, turns it into a field: Enter or blur applies the value (clamped and ordered against the other handle), Escape cancels.
  - The readout has a fixed width, so the bar never resizes with the number.
  - The live lanes move every frame, so they only change custom properties (a clip) and never transition. Focus on a handle is shown by tone, not an outline.
- **ItemRow.** A 44 px link for one item in the list column: its name and, stacked at the right end, the chips "Advanced" (while the item's Simple/Advanced switch is on Advanced) and "L/R 40%". The selected row is `--moon-soft`.
- **PreviewPane.** Under the list, above a drag handle: dragged far enough, or through its chevron, it collapses to its heading. Pause and a larger view sit at the right of the heading. The 3D content itself comes later.
- **GazeView.** A square canvas on `--void` with a faint crosshair and unit circle. The grey dot is the centered gaze, the white dot is the final gaze. It reads the newest snapshot on its own animation frame, not through reactive state.
- **Clamp zones.** Bars given the clamp hatch the white lane outside it with faint diagonal stripes (`--ink` at 30%, a repeated 6 px SVG tile used as a mask, because a repeating gradient rounds each stripe differently and their widths wobble), the range the final value cannot reach. The grey lane is not hatched, since the clamp limits the output only.
- **CopyPaste.** Two compact icon buttons next to a reset: copy (turns into a check for a moment) and paste. They use an in-memory, typed clipboard (`state/clipboard.svelte.ts`): a range pastes only into ranges and a curve only into curves, and only between axes of the same domain. The paste tooltip shows what would land. They sit on item rows, the Sensitivity and Clamping headings of Advanced mode, and the curve editor toolbar, where a pasted curve follows the editor's symmetry.
- **RangeChip.** A small dark pill showing a range as "−0.62 – 0.58". It sits at the end of the axis name on item rows and at the end of the Sensitivity and Clamping headings of Advanced mode. Clicking it turns it into two fields; Enter or leaving both commits, Escape cancels, and typed ends are clamped and ordered.
- **CurveEditor.** The graph-mode editor: the curve is drawn from points Rust sampled, points are dragged or moved with arrow keys (Shift for bigger steps), and the live input and output are marked on it. The real output, the clamped curve, is the solid line; the curve through the points is drawn dashed in the same colour under it, so the dashes only show where the clamp cuts in. The live dot is this side's clamped output, without the L/R blend. On signed axes a Symmetric switch keeps the curve point-symmetric: the origin point is fixed and drawn faint, and every edit applies to a point and its mirror. Presets sit in a `Menu`. It is at most 28 rem wide, centred with its tools under it, and those tools take two fixed lines when the editor is under 27 rem.
- **Axes of Advanced mode.** `AdvancedPane` has one panel per side, with the axes side by side at equal widths and a line between them that takes width from neither. Under 40 rem of panel the axes stack. An axis in graph mode with 44 rem or more moves Filter and Clamp beside the curve, in a column of at least 22 rem, so a wide pane is not left empty. A range is a bar that simply grows, so it stays in one column.
- **AutoCalibrateOverlay.** The one full-window moment of everyday use. While an automatic job runs, the window is covered by a calm overlay with the countdown and a Cancel button, and the rest of the app is inert. A job of several steps stops before each one: its instructions stand alone in large, bright text over a primary Start button, and nothing counts down until the user presses it. It ends by itself when the job ends. Only the first run and the tutorial (section 8) also take over the window.

## 8. First run and tutorial (`src/lib/components/tutorial/`, `shell/FirstRun`)

The aim is to be understood at one glance. So these screens are louder than the rest of the app: large words, few of them, and a picture or a movement instead of a paragraph.

- **Dark in every palette.** The highlight darkens the page (`--tour-veil`) and writes on the dark in white, with the words that matter in gold, so its colours don't follow the palette. The buttons on it do.
- **One thing at a time.** What to do next stays lit, with a thin, slightly see-through dashed white line around it and an arrow from the words. The dark part takes no presses. What the instruction needs besides its target stays lit as well, such as the picture while the LED is adjusted. **Highlight off** gives the whole page back.
- **No card and no shadow behind the words.** The page behind them is blurred instead, more so towards the words, so the blur has no edge. That fits light palettes as well as dark ones.
- **PointerDemo** shows the press, the slide or the drag on the target, over and over. It is left out where nothing has to be pressed.
- **StepRow** is a `--dusk` pill at the bottom of the window with an icon per step: done ones in `--ok`, skipped ones with a dashed outline, the current one unfolded with its name. Pages, dialogs and toasts end above it: it sets `--tour-room` to the height it takes.
- **StepScreen** opens each step with its icon, its name and one line about it. What the step still needs, such as SteamVR, is said there and not on the page.
- **Drawings** are flat SVG in one style with few details, in palette tokens. The tracker only needs its outline and its LED in the right place.
- **Side notes** go small under the buttons, so the large words stay the only thing to read first.
- **Reduced motion** drops the pointer and the transitions; the highlight then simply stands at the next place.

## 9. Copy and i18n

- Every visible string is a Paraglide message (`messages/en.json`, imported as `m.key()`). Keys are sorted. Korean is in `messages/ko.json`, where text that only developer mode or special builds show stays in English. A test keeps its keys a subset of English, and a key missing there shows the English text.
- The locale comes from the UI settings through a custom strategy (`src/lib/i18n.ts`). Messages are not reactive, so the layout re-renders under `{#key locale}`.
- Write for the user:
  - "Search again", not "Probe".
  - Buttons name their result: "Forget device", "Pair".
  - Errors say what happened and what to do next.
- Longer texts are Markdown files with one file per language: `SAFETY.md` and `docs/guide/`. The app shows them as they are, so they are also the text to link to.
- No text says that LunaTrack complies with a safety standard, since nobody has tested it. A test checks the safety notice for the word.

## 10. Reviewing the UI without a device

`pnpm dev`, then open `http://localhost:1420/` in a browser. Outside Tauri, a dev-only mock backend (`src/lib/mock/`) serves three devices, a running session and synthetic camera frames. The query strings `?mock=empty`, `?mock=fail` and `?mock=slow` show the empty, failed and slow startup states, `?mock=first` a new PC with the welcome and the tutorial (`?mock=first-novr` without SteamVR), `?mock=notice` the safety notice alone, `?mock=update` newer versions of the app, the firmware and the eye model, and `?mock=offline` a check for one that fails. Production builds do not include the mock.
