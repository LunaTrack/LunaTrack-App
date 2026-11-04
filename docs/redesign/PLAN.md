# Workbench redesign: work plan

Design decisions are in `README.md`; this file only divides the work. Each milestone ends with `pnpm check`, `pnpm test` and `pnpm build`, then the user reviews it visually.

## Decisions that apply throughout

- **Saved data:** `UiSettings` gains `paneSizes` (pane id to pixels) and `advancedItems` (item ids left on Advanced). The Simple/Advanced switch is a view choice, so it stays out of the calibration data, and the calibration schema does not change. Older `ui_settings.json` files load, because missing fields take their defaults.
- **Messages:** agents running in parallel do not edit `messages/en.json`. Each writes its new keys to its own fragment file outside the repository, and the orchestrator merges them, sorted.
- **Parallel agents** do not build or run git. The orchestrator builds, reviews and integrates.
- **Shared files:** a work item changes only the files it owns. If it needs a change elsewhere, it reports that instead of making it.

## R1: Shared pieces and shell

Afterwards the app runs in the new shell, and the pages keep their old content inside it.

| Item | Scope | Owns | Depends on |
|---|---|---|---|
| R1.1 Saved data and stores | New `UiSettings` fields with Rust tests; TypeScript types and defaults; pane size and advanced item methods on the settings store; toast store | `src-tauri/src/settings.rs`, `src/lib/api/types.ts`, `src/lib/state/settings*`, `src/lib/state/toast*` | none |
| R1.2 Primitives | `Splitter`, `SplitPane`, `IconButton`, `ValueSlider`, `Select`, `Tabs`, `Separator`, `Toaster`; visible slider handle; stepper grid; panel separators; `ParamRows` and `SettingRow` follow the new rules | `src/lib/ui/`, `src/lib/components/settings/ParamRows.svelte`, `SettingRow.svelte` | R1.1 interfaces only |
| R1.3 Shell | Title strip, version capsule, rail, session card, collapsed capsule, layout; remove dock and pill; replace the height tokens | `src/lib/components/shell/`, `src/routes/+layout.svelte`, `src/app.css` | R1.1, R1.2 |

R1.1 and R1.2 run in parallel, then R1.3.

## R2: Pages

Each item owns one page, so all four run in parallel.

| Item | Scope | Owns |
|---|---|---|
| R2.1 Devices | List column with Search again; detail header; tabs Overview, Status, Configuration, Wi-Fi and encryption, Firmware, Sessions; notices; dialogs unchanged | `src/routes/devices/`, `src/lib/components/devices/` |
| R2.2 Tracking | Camera tiles, capture bar, right panel with target switch and collapsible sections, preview ownership, `viewHold` review | `src/routes/tracking/`, `src/lib/components/tracking/` |
| R2.3 Calibration list and simple mode | List column with stacked chips; resizable preview; detail header with Simple/Advanced switch; simple panels and rows; persisted switch and `Advanced` chip; route removal | `src/routes/calibration/`, `ItemTile`, `SideSection`, `RecenterButton`, `GazeView`, new list and preview components |
| R2.4 Settings | Appearance, Calibration, Developer only; bound addresses move to Developer; `sections.ts` and tests | `src/routes/settings/`, `sections*`, `SettingsNav`, `AppearanceSection`, `CalibrationSection`, `DeveloperSection` |

After the four finish, the orchestrator deletes what they left unused, such as `ConnectionSection`, `DeviceSection`, `UpdateSection` and the popups.

## R3: Calibration advanced mode

Runs after R2.3, which provides the mode switch and an empty advanced pane.

| Item | Scope | Owns |
|---|---|---|
| R3.1 Filter section | Filter dropdown, visible Fine tune button, strength slider with exact value | `FilterControls` |
| R3.2 Axis panel | Side switch, Mode switch (Range/Graph), one panel per axis, Sensitivity section (curve or range, Presets dropdown, Symmetric, copy, paste, reset), Clamp section (exact chip, copy, paste, reset, bar) | `AxisPanel`, the advanced pane from R2.3 |

Run these in parallel, with `FilterControls` keeping its props stable.

## R4: Acceptance and documents

Runs in this order.

| Item | Scope |
|---|---|
| R4.1 Function walk | Check every row of `boards/FunctionMap.dc.html` against the code and against `main`; list and fix what is missing |
| R4.2 Clean-up | Remove unused components, messages, tokens and routes |
| R4.3 Documents | Update `docs/design.md` and `docs/frontend.md`, including the rule changes in README section 3 |

## Status

- [x] R1
- [x] R2
- [x] R3
- [x] R4
