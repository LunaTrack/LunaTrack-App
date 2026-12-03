# Workbench UI redesign: design choices and working context

The PC app's layout is being redesigned. The user approved "Direction A, Workbench" after two rounds of review. All current functions stay. The app on `main` is the functional reference and stays untouched; this work happens on `feature/ui-redesign`.

## 1. Sources

- `boards/*.dc.html`: snapshot of the approved design, one wireframe per screen. Read them for layout and exact sizes. They are mock-ups in inline styles, not code to copy, and values such as `00 fps` or `[Filter mode]` are placeholders.
  - `Main.dc.html`: Calibration, simple mode, with toasts
  - `AdvStacked.dc.html`: Calibration, advanced mode
  - `ADevices.dc.html`, `ATracking.dc.html`, `ASettings.dc.html`: the other pages. Tracking also shows the out-of-date version capsule.
  - `ACollapsed.dc.html`: collapsed side rail
  - `FunctionMap.dc.html`: where every current function goes. This is the acceptance list.
- `docs/design.md`: tokens, primitives and calibration components. `docs/frontend.md`: stores, data flow and page behaviour. The tokens stay; section 3 below lists the rules that change.
- The boards use Inter and Outfit only as stand-ins. The app keeps Pretendard and Gmarket Sans.

## 2. Shell

The floating dock, the 80 px header and the status pill go away.

| Part | Decision |
|---|---|
| Title strip | 36 px, `--void`, drag region. Logo, "LunaTrack", version capsule, then the existing caption buttons and maximize logic from `TitleBar.svelte`. |
| Version capsule | Pill with the **app** version (not firmware) next to the title. Green `--ok` when latest. When out of date, gold `--star` with a small update icon to the right of the text. Function deferred: no update check and no click action yet (later: an out-of-date click opens the GitHub release page, a latest click does nothing). |
| Side rail | Default 184 px, `--void`. Devices, Tracking, Calibration, Settings: 44 px rows, icon and label, active row `--moon-soft`. Session card at the bottom. |
| Rail resize | A 7 px handle only, no collapse button. Dragging resizes it. Dragging far enough collapses it to 64 px, icons only. Dragging back expands it. |
| Session card | Device name, state dot, state text, fps and ping, Stop and Restart (Start when stopped). It replaces the status pill, and capture is controllable from every page. |
| Collapsed session | Vertical capsule on `--dusk`, padding 4 px, gap 8 px. Status dot (10 px) centred in a transparent 36 px circle, so its margins match the buttons. Then circular 36 px stop (play when stopped) and restart buttons. |
| Page layout | Rail, then a list column where the page has one, then the detail pane. Every divider is a drag handle. List defaults: Calibration and Settings 232 px, Devices 264 px. The Tracking settings panel is on the right, 360 px at its narrowest. |
| Toasts | Stack at the bottom right of the content, 280 px wide, `--twilight-hi`, `--lift`, dismiss button. Info uses `--info`, errors `--bad`. Short-lived action failures move here. Lasting states (taken over, reconnecting, offline, encryption refused) stay inline. The user accepts that this split can change later. |

Resizing is design work for this branch, so build one shared splitter component (pointer drag, arrow keys, optional collapse threshold) and remember the sizes per pane. Prefer the backend's UI settings if adding fields is cheap; otherwise use `localStorage` in a try/catch.

## 3. Rules that change from `docs/design.md`

Update that document and `docs/frontend.md` as the last step.

- Separators are now wanted inside panels between sections (1 px `--twilight-hi`). "Separated by tone, not lines" no longer holds there.
- Every slider shows a handle, and every numeric slider or range also has an exact value field (`RangeChip` pattern). This includes filter strength and clamp.
- Things that act are real buttons. Copy, paste and reset are icon buttons, never text.
- Choices with more than a few options are dropdowns (filter mode, presets).
- Steppers in one list share one width (grid of 36, 72, 36 px).

## 4. Pages

**Calibration.** List column: groups and items, preview below.
- Item chips stack vertically at the row's right end: `Advanced` above `L/R 00%`, either alone when only one applies. `Advanced` shows while the item's Simple/Advanced switch is on Advanced (`advancedItems` in the UI settings).
- Simple and Advanced are separate. Simple holds nothing it does not show, so switching back to it asks first if the item has a graph fit, custom filter or changed clamp, then turns those off: Range mode, Inherit, default clamp. They are saved (`advancedSnapshots` in the UI settings, and the curve stays in the calibration) and come back when the item returns to Advanced; a range edited on Simple is kept. An item that holds such values when the page loads counts as Advanced.
- Preview: a horizontal line above it with a drag handle. Drag to resize; drag far enough to collapse. The chevron collapse button stays. Pause and larger-view buttons sit at the right of its heading. The 3D content itself is still "later".
- Detail header: item title, Simulated badge, Simple/Advanced switch. Advanced is a mode of this pane now, replacing the `[item]/[side]/advanced` drill-down.
- Both modes share the top: Auto calibrate (gold, Simple only, disabled in Advanced), Recenter, Reset center, Undo, L/R sync; gaze views at the top right.
- Simple mode: one panel per side with a separator under its heading. Each row: axis name, range chip, `RangeBar`, live value, copy, paste, reset.
- Advanced mode: both sides on one page, stacked in the same order as Simple. Each side's panel has its own **Mode** switch with **Range/Graph** in the heading. Inside it the axes stand side by side, each with three sections split by separators:
  1. Filter dropdown, Fine tune as a visible button, Strength slider with exact value.
  2. **Sensitivity** heading, curve editor or range, Presets dropdown, Symmetric switch, copy, paste, reset.
  3. **Clamp** heading, exact range chip, copy, paste, reset, then the bar.

**Tracking.** Three selectable camera tiles (selected uses `--moon-soft`) with feed, warning badge, figures and Crop. Developer-only figures stay gated. A capture bar below: state, Start, Stop, Restart, epoch in developer mode, Pause tracking (later).
- Right panel target switch: Global, Left, Right, Face. Global holds the capture settings.
- Panel: title such as "Left eye settings", then collapsible sections split by separators: Exposure, Image, Sensor and IR LED, Crop for tracking. Save on device and Reset at the bottom. Developer rows (blanking, XCLK, sensor register) stay gated.
- Crop stays a dialog (`CropPopup`).

**Devices.** List column of device cards, Search again at its bottom (moved from Settings > Connection). Detail header: name, badge, primary action (Connect, Pair or Disconnect; connect without encryption stays). Tabs: Overview, Status, Configuration, Wi-Fi and encryption, Firmware, Sessions. Notices sit under the tabs.
- Overview: Connection facts (used by, address, ID, ping, last seen) and Pairing (auto-connect, pair again, forget).
- Status and Sessions replace their popups. Configuration, Wi-Fi and encryption (band notices, setup mode, encryption), and Firmware (update, device information) move from Settings.
- Pair, takeover and forget stay dialogs. Keep every existing disabled state and developer gate.

**Settings.** App-level only: Appearance, Calibration, Developer. Connection, Device and Update leave. Bound network addresses move to Developer. Update `sections.ts` and its tests.

**Unchanged.** Splash and startup errors, look-around overlay, tab crossfade, reduced motion.

## 5. Suggested work order

1. Shared pieces and shell: splitter, toasts, icon button, exact-value slider, rail, session card and capsule, title strip, layout. Remove dock and pill.
2. In parallel, one piece per page, since their files do not overlap: Devices, Tracking, Calibration simple and list, Settings.
3. Calibration advanced mode, after simple mode.
4. Go through `FunctionMap.dc.html` line by line, then update `docs/design.md` and `docs/frontend.md`.

## 6. Working rules

- First `pnpm install` in this worktree; `node_modules` is not shared.
- Check with `pnpm check`, `pnpm test` and `pnpm build`. `pnpm dev` serves the mock backend at port 1420 for the user's review; the user does the visual review, so take no screenshots.
- Every visible string is a Paraglide message in `messages/en.json`, keys sorted. Keep the backend and IPC unchanged unless a function needs it. Colours come from tokens. Icons come from `@lucide/svelte`.
- No absolute paths and no internal checkout names in repository content.
- Commit only when the user asks, with explicit paths. Integrate into `main` with `git merge --no-ff`.
