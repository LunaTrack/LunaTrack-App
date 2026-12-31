# Svelte frontend: code review notes (M6, updated for M8, M9, the Workbench redesign and onboarding)

A reviewer's guide to the Svelte 5 frontend in [`src/`](../src): the API layer, the state stores, the components and the one route. It is checked against the source and the unit tests. The Tauri side it calls is described in [`app-backend.md`](app-backend.md), whose section 10 is the IPC contract this frontend implements. Sections 10.3 and 10.4 there are the reference for events and frames.

## 1. Overview and scope

The M6 milestone delivered a functional frontend and nothing more. The bullets below describe M6; M8 replaced the unstyled panels with the styled pages in section 6, and the Workbench redesign gave those pages their present layout.

- **Functional, unstyled.** The UI is plain HTML with the default browser styling, plus three small inline `<style>` blocks (page layout, the camera canvas and the log scroller). Visual design is deferred to a later milestone.
- **Covers the whole control surface.** Build and startup status, network addresses, devices (probe, pair, connect, disconnect, forget, auto-connect), session and capture control, the embedded simulator, three camera views, statistics and a log.
- **Unit tests only.** The five test files cover the pure logic (parsing, rendering, log bounding, rate metering, the reducer). **No GUI test was done** for this milestone: the components have not been driven in the Tauri window, and no end-to-end run against the simulator is recorded here.

The app is a SvelteKit SPA with `ssr = false` and `adapter-static` (see [`src/routes/+layout.ts`](../src/routes/+layout.ts)). It runs inside the Tauri webview; every backend call goes through `@tauri-apps/api`.

## 2. Layout of `src/`

| Path | Role |
| --- | --- |
| [`src/routes/`](../src/routes) | One folder per page: `devices`, `tracking`, `calibration` (`[item]`, whose bare address opens the item shown last, or the first) and `settings/[section]`. `+layout.svelte` owns startup (`state/startup.svelte.ts`) and the shell, and mounts the toasts, the automatic calibration overlay, the first run, the tutorial and the guide dialog. |
| [`src/routes/+layout.ts`](../src/routes/+layout.ts) | `ssr = false`: SPA mode, no server rendering. |
| [`src/app.html`](../src/app.html) | The SvelteKit HTML shell. |
| [`src/lib/api/types.ts`](../src/lib/api/types.ts) | TypeScript mirrors of the Rust serde types, plus `NO_FAULTS`. |
| [`src/lib/api/commands.ts`](../src/lib/api/commands.ts) | One typed wrapper per `invoke` command, and `toError`. |
| [`src/lib/api/events.ts`](../src/lib/api/events.ts) | `listenClientEvents` for the `client-event` Tauri event. |
| [`src/lib/api/frames.ts`](../src/lib/api/frames.ts) | Frame constants, `parseFrame` and `subscribeFrames` (the binary channel). |
| [`src/lib/state/reducer.ts`](../src/lib/state/reducer.ts) | Pure reducer for `ClientEvent`s and `captureAvailability`. |
| [`src/lib/state/client.svelte.ts`](../src/lib/state/client.svelte.ts) | `client`: the reactive store for devices, session, stats and log. |
| [`src/lib/state/app.svelte.ts`](../src/lib/state/app.svelte.ts) | `app`: the reactive store for build info and network info. |
| [`src/lib/state/log.ts`](../src/lib/state/log.ts) | `appendLog`, a bounded log (500 lines). |
| [`src/lib/state/frames.svelte.ts`](../src/lib/state/frames.svelte.ts) | Latest-frame buffers per stream (not reactive). |
| [`src/lib/state/landmarks.ts`](../src/lib/state/landmarks.ts) | Latest landmarks per camera (not reactive), subscribed only while a view holds them. |
| [`src/lib/state/avatarFeed.ts`](../src/lib/state/avatarFeed.ts) | Latest values for the avatar preview (not reactive), subscribed only while a view holds them. |
| [`src/lib/avatar/`](../src/lib/avatar) | The avatar preview: `mapping.ts` (values to a pose), `rig.ts` and `orbit.ts` (eye bones, shape keys, the mouse view), `scene.ts` (three.js), and `client.ts`, `protocol.ts` and `scene.worker.ts` around the drawing worker. |
| [`src/lib/state/action.svelte.ts`](../src/lib/state/action.svelte.ts) | `Action`: pending and error state for one user action. |
| [`src/lib/render.ts`](../src/lib/render.ts) | `grayToRgba`: expands grayscale pixels into a reused RGBA buffer. |
| [`src/lib/components/`](../src/lib/components) | Components by area: `shell/`, `devices/`, `tracking/`, `calibration/`, `settings/`, `tutorial/` (section 6). |
| [`src/lib/tutorial/`](../src/lib/tutorial) | The tutorial without its looks: `steps.ts` (the steps and what finishes them), `bubbles.ts` (which instruction is next), `targets.ts` (the elements it can point at), `spotlight.ts` (the geometry of the highlight), `setup.ts` (the pages of the setup guide). |
| [`src/lib/state/tutorial.svelte.ts`](../src/lib/state/tutorial.svelte.ts), [`firstRun.svelte.ts`](../src/lib/state/firstRun.svelte.ts), [`guide.svelte.ts`](../src/lib/state/guide.svelte.ts) | `tutorial`, `firstRun` and `guide`: where the user is with the tutorial, what covers the app before the safety notice is confirmed, and which guide is open. |
| [`src/lib/guides.ts`](../src/lib/guides.ts), [`links.ts`](../src/lib/links.ts), [`notices.ts`](../src/lib/notices.ts) | The Markdown guides that ship with the app, links that open in the browser, and the licences of the included files. |
| [`src/lib/ui/`](../src/lib/ui) | Shared primitives, listed in `design.md` section 6. |
| [`src/lib/state/sim.svelte.ts`](../src/lib/state/sim.svelte.ts) | `sim`: the embedded simulator's key, address and faults, kept across pages. |
| [`src/lib/state/calibration.svelte.ts`](../src/lib/state/calibration.svelte.ts) | `calibration`: layout, calibration, filter specs, the live snapshot, the running job, edits and watching (section 4.9). |
| [`src/lib/state/calibration.ts`](../src/lib/state/calibration.ts) | Pure helpers: defaults that mirror the Rust ones, `applyEdit`, `findItem`, `effectiveFilter`, `actionKey`. |
| [`src/lib/calibration/labels.ts`](../src/lib/calibration/labels.ts) | `layoutLabel`: a layout label is an i18n key or plain text. |
| [`src/lib/calibration/guide.ts`](../src/lib/calibration/guide.ts) | The title and text of each step of the guided calibrations, for the page and the headset. |
| [`src/lib/calibration/vr-text.ts`](../src/lib/calibration/vr-text.ts) | Draws text for the headset on a canvas, in the app's language and fonts (`docs/vr.md`). |
| [`src/lib/calibration/wrap.ts`](../src/lib/calibration/wrap.ts) | `wrapText`: breaks a text into even lines that fit a width. |
| [`src/lib/mock/calibration.ts`](../src/lib/mock/calibration.ts) | The browser mock of the calibration commands (section 8.3). |
| [`src/lib/debounce.ts`](../src/lib/debounce.ts) | `debounce` with `flush` and `cancel`, for sliders that save or send while dragged. |

The `.test.ts` files sit beside the code they test (section 8). The `*.svelte.ts` files are the reactive stores (Svelte 5 runes); the other `.ts` files are plain TypeScript with no Svelte dependency.

## 3. API layer

### 3.1 Types

[`types.ts`](../src/lib/api/types.ts) is hand-written and mirrors the Rust serde output. Nothing is generated, so the comment at the top of the file is the only link to `crates/client/src/events.rs` and `src-tauri/src/{commands,sim}.rs`. A change on the Rust side needs a matching change here.

| Type | Wire shape and notes |
| --- | --- |
| `ClientEvent` | Adjacently tagged: `{ type, data }`, with `type` one of `devices`, `session`, `stats`, `log`. |
| `SessionState` | Internally tagged by `kind`: `idle`, `discovered`, `pairing`, `connecting`, `connected` (with `capture` and `epoch`), `recovering` (with `reason`), `offline`. |
| `CaptureView` | `stopped`, `starting`, `running`, `stopping`, `fault`. |
| `SessionView` | `{ state, deviceId, deviceName }`; `deviceId` and `deviceName` are null without an active device. |
| `DeviceView` | Camel-cased flags (`discovered`, `active`, `paired`, `connected`, `needsPairing`, `autoConnect`), `addr` as `"ip:port"` or null, `lastSeenUnixMs` or null. |
| `StatsView` | `streams` (always three entries), `control` (`pingRttMs`, `restarts`, `lastRestartReason`), `badDatagrams`, `foreignDatagrams`. |
| `LogLine` | `{ tsUnixMs, level, message }`; `level` is `info`, `warn` or `error`. The message text is not a stable code. |
| `BuildInfo` | `{ embeddedSim, version, startupError }`. |
| `NetworkInfo`, `SimStarted`, `SimFaults` | Results and arguments of the network and simulator commands. `SimFaults` types every field as required, although the wire accepts them as optional. |

### 3.2 Commands

[`commands.ts`](../src/lib/api/commands.ts) has one exported function per command in [`app-backend.md` section 10.1](app-backend.md#101-commands). Each is a one-line wrapper over a private `call<T>` helper, which turns a rejection into an `Error`.

Tauri rejects with a bare string, not an `Error`, so `toError` normalizes every rejection: an `Error` passes through, a string becomes `new Error(text)`, and anything else goes through `String(...)`. Callers must not read `.message` from a raw `invoke` rejection; the wrappers already prevent that.

### 3.3 Events

`listenClientEvents(handler)` listens on `client-event` (exported as `CLIENT_EVENT`) and passes each payload to the handler. It returns the Tauri `UnlistenFn`. Events are not replayed (see [`app-backend.md` section 10.3](app-backend.md#103-the-client-event-event)), so the page reads snapshots itself at start-up (section 5).

### 3.4 Frames

Frames do not go through JSON. `subscribe_frames` sends one binary `ArrayBuffer` per frame over a Tauri `Channel`. The layout below is the one in [`app-backend.md` section 10.4](app-backend.md#104-the-frame-channel) and in `src-tauri/src/frames.rs`.

| Offset | Size | Type | Field | Notes |
| --- | --- | --- | --- | --- |
| 0 | 1 | `u8` | `stream` | Camera 0 to 2. |
| 1 | 1 | `u8` | reserved | Always 0; not checked. |
| 2 | 2 | `u16` LE | `epoch` | Read with `DataView.getUint16(2, true)`. |
| 4 | 8 | `u64` LE | `frameIndex` | Read with `getBigUint64(4, true)` into a `bigint`, so values above 2^53 stay exact. |
| 12 | 50 176 | `u8[224 x 224]` | pixels | Grayscale, row-major. |

The constants are `FRAME_SIDE` (224), `FRAME_PIXELS` (50 176), `FRAME_HEADER_BYTES` (12) and `FRAME_MESSAGE_BYTES` (50 188).

`parseFrame(buf)` does three things:

1. **Length check.** Any buffer whose length is not exactly 50 188 bytes throws `frame message is N bytes, expected 50188`.
2. **Header decode.** Stream, epoch and frame index are read through a `DataView`, because the fields are not aligned to their size.
3. **Zero-copy pixels.** `pixels` is `new Uint8Array(buf, 12, 50176)`, a view into the received buffer, not a copy. The unit test checks that its `buffer` is the original `ArrayBuffer`.

`subscribeFrames(onFrame)` creates a `Channel<ArrayBuffer>`, runs `parseFrame` on each message and passes valid frames to `onFrame`. A message that fails the parse is dropped with `console.warn`, and the stream keeps going. It then calls `invoke('subscribe_frames', { channel })`.

Two properties of the Rust side shape this code:

- A second `subscribe_frames` replaces the first subscriber at once. `unsubscribeFrames()` invokes `unsubscribe_frames`, which drops the channel on the Rust side; frames are then discarded until the next subscribe. `subscribeFrames` itself returns `Promise<void>` and offers no cancel.
- The Rust side forgets the channel after a failed send (the webview went away). The frontend re-subscribes on load, which is why `subscribeFrames` runs at every page start (section 5).

## 4. State

### 4.1 The pure reducer

[`reducer.ts`](../src/lib/state/reducer.ts) holds all the logic that does not need Svelte.

- `ClientSnapshot` is `{ devices, session, stats, log }`. `EMPTY_SNAPSHOT` is the value before any data arrives.
- `reduceClientEvent(snapshot, event)` returns a new snapshot for each event type. Unchanged parts keep their identity: a `session` event leaves `devices` the same object. The `log` event appends through `appendLog`.

### 4.2 `captureAvailability`

`captureAvailability(state)` decides which capture buttons are enabled. It is the only place that encodes this rule, and both the tests and the capture controls (`CaptureBar.svelte`, `SessionCard.svelte`, `DeviceStatusGroup.svelte`) use it.

| Session state | Start | Stop | Restart | Get status |
| --- | --- | --- | --- | --- |
| No snapshot yet (`null`) | no | no | no | no |
| Any kind other than `connected` | no | no | no | no |
| `connected`, capture `stopped` | yes | no | no | yes |
| `connected`, capture `fault` | yes | no | no | yes |
| `connected`, capture `starting` | no | yes | no | yes |
| `connected`, capture `running` | no | yes | yes | yes |
| `connected`, capture `stopping` | no | no | no | yes |

Only a connected session accepts capture commands. `Start` is offered after a stop or a fault, `Stop` while capture is starting or running, and `Restart` only while running. `Get status` needs only a connection.

### 4.3 The client store

[`client.svelte.ts`](../src/lib/state/client.svelte.ts) exports `client`, an instance of `ClientStore`. Its four fields are `$state.raw` (devices, session, stats, log), so assignment, not deep mutation, drives updates.

- `handle(event)` builds a snapshot from the current fields, runs `reduceClientEvent`, and writes back all four fields. Identity-preserving reduction keeps this cheap.
- `clearLog()` empties the log.
- `refresh()` calls `listDevices`, `getSession` and `getStats` with `Promise.allSettled`. Each fulfilled result is written to its field, so one failing call does not block the others. It returns the first error message, or null when all three succeed.

### 4.4 The app store

[`app.svelte.ts`](../src/lib/state/app.svelte.ts) exports `app`, which holds `buildInfo` and `networkInfo`. Its `startupError` getter reads `buildInfo.startupError`. `loadBuildInfo()` and `loadNetworkInfo()` catch their own errors and return the message (or null), so the caller decides what to show.

### 4.5 The log ring buffer

[`log.ts`](../src/lib/state/log.ts) defines `LOG_CAPACITY = 500` and `appendLog(lines, line, capacity)`. It appends and then drops from the front when the length exceeds the capacity. It returns a new array and never mutates its input. The reducer and the client store use it through the default capacity.

### 4.6 The frames store

[`frames.svelte.ts`](../src/lib/state/frames.svelte.ts) is the bridge between the frame channel and the canvases. It is deliberately **not** reactive for pixels:

- `latest[stream]` holds the newest `FrameMessage` for each of the three streams, and `fresh[stream]` says whether it has not been drawn yet. Both are plain variables.
- `pushFrame(frame)` ignores a stream number of 3 or more, stores the frame as latest and sets `fresh`. An older frame that was not yet drawn is replaced, so the UI always shows the newest frame.
- `new FrameReader(stream)` keeps one viewer's position: `next()` returns the newest frame, and null when nothing arrived since its last call. Each viewer has its own, so the crop popup and the camera tile each get every frame. A reader starts at the present, so it never shows a frame from before it existed.

Nothing here counts frames. The fps figures the UI shows are the backend's `decodeFps` per stream (`client.stats`), counted over each second: the page receives at most 30 frames per second per stream, so its own receive rate would cap a 60 fps camera at 30.

### 4.7 The rate meter

Removed with turbo mode; see the note above.

### 4.8 The action helper

[`action.svelte.ts`](../src/lib/state/action.svelte.ts) defines `Action`, a per-component helper with reactive `pending` and `error` fields. `run(fn)` does the following:

- If a run is already pending, it returns `undefined` at once. Overlapping runs are refused, not queued.
- Otherwise it sets `pending`, clears `error`, awaits `fn`, and returns the result.
- On a throw it stores the message in `error` and returns `undefined`. It never rethrows.

`runToast(fn)` does the same and also shows a failure as a toast, for a failure that passes. Every component creates its own `Action`, so one panel's busy state does not block another.

### 4.9 The calibration store

[`calibration.svelte.ts`](../src/lib/state/calibration.svelte.ts) mirrors the backend calibration service (see [`calibration.md`](calibration.md)). It loads lazily: the calibration routes and the Settings pages call `load()`, and several callers share one load.

- **Data.** `layout`, `warning`, `unavailable` (the actions the engine cannot run), `calibration` and `specs` (filter parameters). Rust does every calculation; the store only holds results.
- **Edits.** `edit(edit)` applies the change locally with `applyEdit` so the UI reacts at once, sends it, and replaces the state with the normalized answer. When edits overlap (a dragged slider), only the answer of the newest one is shown. A rejected edit restores the last confirmed calibration. `applyEdit` also previews `resetCenter` and, given the layout, `resetAxis`; whole-side and whole-item resets are left to the backend.
- **Previews.** `preview(edit)` is for the frames of a drag (L/R sync, range and clamp handles, filter strength, curve points). It applies the edit locally at once and sends `edit_calibration` with `persist: false` at most once per animation frame, so nothing is written to disk. `PreviewQueue` (`preview.ts`) keeps only the newest edit per target (`targetKey`), and one batch is in flight at a time so the backend sees them in order. The answers of previews are not shown, since the final `edit` of the drag answers with the normalized calibration; a refused preview restores the confirmed calibration and reports through its `onError`. `edit` cancels a waiting preview of the same target and waits for a preview already on its way, so a late preview can never overwrite it.
- **Live values.** `watch(item)` subscribes to the snapshot channel; a replaced watch ignores late snapshots of the old one. The newest snapshot is kept in a plain field (`latest()`, for canvas loops) and published to `live` at most once per animation frame. `job` and `jobResult` derive from `live`.
- **Jobs.** `startJob`, `confirmStep`, `cancelJob` and `undoJob`. A successful `jobResult` makes the store fetch the calibration once.
- **Presets.** `loadPresets(domain)` caches the curve presets per domain.

The `watchItem` helper in `components/calibration/watch.svelte.ts` watches an item for the life of a page and unwatches on teardown.

## 5. Startup sequence

> **Superseded since M6.** The sequence now lives in [`startup.svelte.ts`](../src/lib/state/startup.svelte.ts), is started by `+layout.svelte`, and shows a splash screen. The steps and their order below still hold; the Refresh button no longer exists, and `app.startupError` ends the start before any page renders.

The M6 page ran the following in `onMount`. The order matters, and each step has a reason.

1. **Build info first.** `app.loadBuildInfo()` is the only command that works when the Rust client did not start. If the call itself fails, its message is shown and the page stops.
2. **Startup-error gate.** If `buildInfo.startupError` is set, the page stops here. The banner and version show, and no other command is sent. Later the template hides every panel (`{#if app.startupError === null}`).
3. **Listen before reading.** `listenClientEvents` is attached before any snapshot is read. An event sent in the gap between the read and the listen would be lost, since events are not replayed. The `disposed` flag is checked here, so a page torn down during the `await` removes its listener at once.
4. **Refresh the snapshots.** `refresh()` calls `client.refresh()` and `app.loadNetworkInfo()` together, and shows the first error in `loadError`.
5. **Subscribe to frames.** `subscribeFrames(pushFrame)` runs last, unless the page was disposed during the refresh. It replaces any earlier subscriber on the Rust side, so a reload always has a live channel.

The cleanup function sets `disposed`, calls the listener's unlisten function, and stops the rate timer. The **Refresh** button calls the same `refresh()` function. It exists because events are not replayed: a missed event, or a `Lagged` warning on the Rust side (see [`app-backend.md` section 10.3](app-backend.md#103-the-client-event-event)), leaves the UI stale until the snapshots are read again. The button is hidden when the client failed to start, and disabled while a refresh runs. It does not re-subscribe to frames.

## 6. Components

Components read the stores directly. The M6 panels (`StartupBanner`, `DevicesPanel`, `SessionPanel`, `StatsPanel`, `LogPanel`, `DevSimPanel`) are gone; their behaviour moved into the pages below.

- **Shell** (`components/shell/`, `ui/SplitPane`). `TitleBar`, `VersionCapsule`, `Rail` and `SessionCard` are described in `design.md` section 5. `SessionCard` takes the place of the status pill and reads `sessionSummary` from `state/status.ts`. Pane sizes are `paneSizes` in the UI settings, written once, when a drag ends.
- **Place** (`state/place.svelte.ts`). A page is gone as soon as another one opens, so the device and its tab, the camera and the open sections of its settings, the calibration item and the settings section are kept here until the app closes. A link with `?tab=` means the device in use, so it drops the pick.
- **Devices** (`routes/devices`, `components/devices/`). The list column has a `DeviceCard` per device (status badge, address, short id, relative last seen) and **Search again**, which calls `probe` and stays busy for 1.2 s, about as long as the answers take. `DeviceDetails` is the detail header for the selected device, with its primary action, then `DeviceNotices` and the tabs: Overview, Status, Configuration, Wi-Fi and encryption, Firmware, Paired PCs. The tab is page state, and `isFormTab` in `devices.ts` says which tabs hold a form. Changing tab or device with edits waiting goes through `UnsavedDialog`. The selection is resolved by `resolveSelection` in `devices.ts`: the user's pick while it exists, else the connected device, else the first.
  - **Overview** (`OverviewTab`): used by, address, ID, ping, last seen, auto-connect, pair again and Forget. **Status** (`StatusTab`, `DeviceStatusGroup`) reads the decoded `STATUS` on opening and on **Refresh**. The epoch, the lowest free memory and the counters show only in developer mode.
  - Connect, Disconnect, auto-connect and Forget run through `Action`. A device that needs pairing offers **Pair...** as its primary action and no Connect; a paired one offers **Re-pair...**. `PairDialog` asks for the key in a password field with a reveal toggle and shows the backend's error under the field. The key is cleared as soon as the attempt starts (section 9).
  - An `active` device this client is not connected to is held by another PC, and the page says so; once a refusal has named the holder (`inUseBy`, unverified), a **Used by** row shows it. Connect never takes over at first (that also succeeds when this client's own session holds the device); only an `IN_USE` refusal, recognized by `isInUseError` in `api/commands.ts` from the start of its message, opens `TakeoverDialog`, which then calls `connect(id, true)`. `PairDialog` does the same: an `IN_USE` refusal replaces the error with the takeover question, and the next submit (with the key typed again) pairs with `takeover`. A session in `takenOver` shows who took the device (or that its session connected from elsewhere) and that nothing reconnects by itself; Connect is the way back.
- **Tracking** (`routes/tracking`, `components/tracking/`). A `CameraTile` per stream (title, a warning badge from `cameraWarning` while the device leaves the camera out of capture, `CameraView`, figures from `client.stats.streams`, two of them only in developer mode, and a toolbar: Crop, then the flips (`FlipButtons`) and the IR LED brightness (`LedButton`), all disabled while not connected), a `CaptureBar` (status, Start, Stop and Restart from `captureAvailability`, the epoch in developer mode, and **Pause tracking**, which rests the models through `tracking.setPaused` while capture and the pictures go on, reads **Resume tracking** meanwhile, and is disabled while no model is chosen), and `SettingsPanel` on the right, at least 360 px wide. Choosing a tile or a target in the panel selects the same camera. `CameraView` keeps the rAF and `ImageData` path of section 7 and shows a placeholder when no frame has arrived for a second.
  - `SettingsPanel` shows Global, Left, Right or Face. Global holds the settings every camera shares, and a camera holds Frame rate, Exposure and Image in collapsible sections, plus a Sensor section only in developer mode (`panelParams.ts` says which parameter goes where). The flips and the IR LED are on the camera tile, and the tracking crop is in the crop popup. Developer rows (blanking, XCLK, sensor register) stay gated. The panel has one `ConfigDraft`, and changing target with edits waiting goes through `UnsavedDialog`.
  - Reset writes the defaults of what the panel shows and the device takes right now (`resetItems`).
  - Every change is this PC's setting for the device at once (app-backend.md section 11.7). The footer has **Save to device** (and Apply in developer mode) as its large buttons, with Reset as an icon that asks for a second click. Under them `ProfileBar` says in small grey text whether the device keeps the same settings; after a failed push it stands out, says that the push is tried again and offers **Try now**. **Save to the device automatically**, with the explanation that settings live on the PC, is in Settings > General. A finished save shows as a toast, so no text moves the buttons. `state/profile.svelte.ts` follows the `capture-profile` event; when a push ends it reloads the UI settings, which hold the device's crops, and after one that worked the capture store. Only the camera clock and the blanking (developer mode) wait for Apply; the crop popup, turbo mode and the frame rate keep their own confirmation, since they set the sensor's timing.
- **Calibration** (`routes/calibration`, `components/calibration/`, `components/settings/Calibration*.svelte`). The layout of [`calibration.md`](calibration.md) drives everything.
  - `+layout.svelte` loads the store, shows the layout warning and a retry on a load error, and holds the list column (`ItemList`, `ItemRow`, the "Simulated" badge) with `PreviewPane` under it. It also marks an item as Advanced when it holds advanced values on loading. The bare address opens the item shown last, or the first one (`openingItemId`): `+page.ts` redirects once the layout is loaded, and `+page.svelte` waits for it the first time.
  - `[item]/+page.svelte` is the detail: the item title and its Simple/Advanced switch, then `ItemActions` (Auto Calibrate, `RecenterButton`, Reset center, undo of the last job, the L/R sync slider, and for gaze items a `GazeView` per side). Auto Calibrate is disabled in Advanced.
- **Avatar preview** (`PreviewPane`, `AvatarView`, `lib/avatar/`). The pane under the item list shows the output on a VRM avatar, mirrored: looking right turns its eyes to the right of the screen.
  - **Values.** `avatarFeed` holds the `subscribe_preview` subscription while a view runs. `avatarPose` turns the named values into shape key weights and two eye angles, and `approachPose` eases towards them; an axis without data eases to rest. The page does this once per animation frame and sends the pose to the worker.
  - **Drawing.** A canvas is handed to `scene.worker.ts` as an `OffscreenCanvas`, so loading the 25 MB model and uploading it to the graphics card stay off the page's thread. Only the worker loads three.js and three-vrm. The page fetches the file once and gives each worker a copy. Closing the view ends the worker, which frees the model and the context. The worker draws at most once per frame of its own.
  - **Model.** `static/models/FacialPreviewFemale.vrm`, VRM 0.x, stored with Git LFS: a checkout without `git lfs` has only a pointer file, so the model fails to load. Face values drive the shape key of the same name, ignoring case; names the model lacks are skipped. The eyes turn by their bones, `EYE_BONE_RATIO` degrees per degree of gaze. `vrm.update()` is not called, since its look-at and expressions would write over the pose. The materials are MToon, so a light follows the camera.
  - **View.** Drag turns, right-drag or Shift-drag moves, the wheel zooms and a double click resets.
  - **Pause and the larger preview.** Pause keeps the picture and releases the subscription. The larger preview is a dialog into which the one view is moved, so nothing loads again and a paused picture and the view's angle stay; beside it are the three cameras (`CameraView` with `frozen` while paused, without landmarks then; a view opened paused shows the next frame). A collapsed pane holds no view unless the dialog shows it. The dialog does not take `viewHold`.
  - Simple renders a `SideSection` per side with a `RangeBar` per axis (handles edit the simple-mode sensitivity range, shown as text next to the axis name and updated while dragging), and a `ResetButton` that resets the axis.
  - Advanced renders `AdvancedPane`: every side stacked, each with a Range/Graph switch and one `AxisPanel` per axis with `FilterControls`, the range or the `CurveEditor`, and the clamp.
  - Simple and Advanced are separate. Simple holds nothing it does not show, so switching back asks first if the item has a graph fit, custom filter or changed clamp, then turns those off. `advancedSnapshot` keeps them in `advancedSnapshots` in the UI settings and `restoreEdits` brings them back on returning to Advanced; a range edited on Simple is kept. `advancedItems` remembers each item's switch. These helpers are in `state/calibration.ts`.
  - `FilterControls` builds the filter mode, strength and "Fine tune" from the parameter specs. It is shared with Settings.
  - `CurveEditor` draws curves sampled by Rust (`sample_curve`); `curve-edit.ts` holds the pure point editing (insert, move, remove, nudge, minimum gap). `AutoCalibrateOverlay` is mounted in the root layout and makes the rest of the app inert while the job runs.
  - Settings > Calibration (`CalibrationSection`) holds the engine rate, the filter defaults and the gaze action durations. Settings > Developer shows the synthetic tracker rate and the engine tick time (`CalibrationEngineGroup`).
- **Settings** (`routes/settings/[section]`, `components/settings/`). App-level only. `sections.ts` lists the slugs (General, Appearance, Calibration, Tracking, Developer, About); the route's `+page.ts` redirects an unknown one to General, and the bare address opens the section shown last. General (`GeneralSection`) holds saving the camera settings to the device automatically, the SteamVR connection (`VrGroup`), the check for new versions (`ReleaseCheckGroup`) and starting the tutorial again (`TutorialGroup`). Appearance applies the text size at once through `settings.preview` and saves it debounced. Developer always shows the **Developer mode** switch (`developerMode` in the UI settings, off by default); the bound addresses, the simulator, faults (presets in `faults.ts`, plus fine-tune sliders, sent debounced), the statistics table, the calibration engine group (with **Keep gaze runs**, `saveGazeRuns`, which writes the gaze run records only while developer mode is on too) and the 500-line log render only when it is on. The simulator and fault controls also need `buildInfo.embeddedSim`.
- **First run** (`shell/FirstRun`, `state/firstRun.svelte.ts`). Covers the app until the safety notice is confirmed: `open` compares `safetyNotice` in the UI settings with `SAFETY_NOTICE_VERSION` in `guides.ts`, so raising that number shows the notice to everybody again. Someone new (no paired device, tutorial never started) is welcomed first, in the language of the PC, and goes on to the setup guide after confirming.
- **Tutorial** (`components/tutorial/`, `state/tutorial.svelte.ts`, `lib/tutorial/`). What the user sees and why is in [`onboarding/PLAN.md`](onboarding/PLAN.md); how it looks is in `design.md` section 8.
  - **State.** `tutorial`, `tutorialStep` and `tutorialMarks` in the UI settings keep the state, the step and how the steps left behind ended, so the tutorial goes on after a restart. The rest is in the store and not in the components, which a language change rebuilds. `opening` says which screen covers the app, and `instruction` what the highlight points at.
  - **Steps.** `TUTORIAL_STEPS` lists each step with its page, what finishes it (`done`, a pure function of the client, tracking and calibration state) and its instructions (`bubbles`). `pickBubble` takes the first instruction whose target is on screen and whose `when` still holds, so nothing has to follow what the user pressed. Step ids are stored and must not change.
  - **Targets.** An element registers with `{@attach tourTarget('captureStart')}` and leaves when it unmounts. To add an instruction: a name in `TourTarget`, the attachment on the element, and an entry in `steps.ts`.
  - **Components.** `DeviceSetup` is the full-window guide with its pages in `setup/`. `StepScreen` opens a step, asks before stopping and checks SteamVR. `TourHighlight` draws the veil, the words and the arrow, with `PointerDemo` on the target. `StepRow` is the row of icons.
  - **With dialogs.** The highlight lies over dialogs and leads through them. Its elements carry `data-tour-layer`, and `Dialog` ignores presses in it; without that, pressing Next would count as a press outside and close the crop popup.
- **Guides** (`shell/GuideDialog`, `shell/GuideButton`, `guides.ts`, `links.ts`). `SAFETY.md` and `docs/guide/*.md` are imported with `?raw` and turned into HTML by `marked`. The HTML is not cleaned, so this is only for files of this repository. The dialog is mounted once in the layout, and `guide.open(id)` shows a document from anywhere. `externalLinks` opens links in the browser through `tauri-plugin-opener`, which allows only the addresses in the capability (app-backend.md section 11.4). A new guide needs both languages, and a new link its address there; `guides.test.ts` checks both.
- **About** (`settings/AboutSection`, `NoticesDialog`, `LicenseText`). The version, the guides, `LICENSE`, and the files and libraries of others in the app (`included-files.json`), whose licence texts are fetched when one is opened. The notices of the crates and JavaScript packages are not in the app but in the installed `licenses/` folder (app-backend.md section 11.5).
- **New versions** (`state/releases.ts`, `state/releases.svelte.ts`, `shell/ReleaseDialog`, `shell/releaseText.ts`, `shell/VersionCapsule`, `settings/ReleaseCheckGroup`, `settings/ReleaseRow`). The app compares three products with their newest releases on GitHub: itself, the tracker's firmware (LunaTrack-C5) and the LunaTrack-LEAP eye model. For the app and the firmware it only tells the user, who then installs the new version themselves; the model it can download. The page asks GitHub's API without a Rust command, since the API allows requests from any page.
  - **What is in use.** The firmware version is the release number in the identity of the connected device, read at each connection, so it is known again after an update restarts the device. An identity without one, such as the simulator's, is not compared. The model version comes from the file (tracking.md, "Imported models") and counts only while the model is the one of the eye slot. Models of other projects are never compared.
  - **The model's download.** `tracking.downloadLeap()` runs `download_leap_model` (tracking.md, "Downloading LunaTrack-LEAP") and selects the model. Its button is in Settings > Tracking while no released LunaTrack-LEAP is stored, and takes the place of the link to the release page in the model's `ReleaseRow` and popup. All of them are busy during one download, and a toast says how it ended.
  - **When.** After the start and then once a day, or an hour later when GitHub did not answer. `checkUpdates` in the UI settings turns this off, and About checks by hand at any time.
  - **What shows.** For the app, the version capsule turns into a button to the release page. For the firmware and the model, a `ReleaseRow` appears where the user updates (the Firmware tab and Settings > Tracking) and on About. Only the check at the start leads to popups, one product after the other, each at most once per start; the firmware's waits until the device is connected. `updatePopup` turns them off. They wait for the first run, the tutorial, a calibration and a firmware update. An automatic check that fails says nothing, since the PC may be on the tracker's own Wi-Fi; one the user asked for shows the failure on About.
  - **Releases.** The tag is the version, with or without a `v` (`v0.2.0`). GitHub leaves out drafts and pre-releases, so they are not announced. The version is in `tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, and a test fails when they differ. The firmware's tag must be the release number in its identity, and the model's tag the version in its file. The check needs a public repository with a release; until then GitHub answers 404, which counts as a failure for the app and as "nothing new" for the other two.
- **Firmware update and device information** (`state/update.ts`, `state/update.svelte.ts`, `components/settings/UpdateGroup`, `DeviceInfoGroup`, `updateText.ts`). Both are on the Firmware tab of Devices (`FirmwareTab`), without a developer gate, though the device information keeps its low-level rows for developer mode. The store lives outside the page, and the backend runs the update on its own task, so changing pages does not disturb it. The update group stays on the page through the restart, while there is no connection. **Update** needs capture exactly `stopped`. Warnings for the same build or an older release never block; two builds of one release cannot be ordered and get none. Success shows only on *confirmed*. How an update ended shows in a popup (`shell/UpdateResultDialog`), mounted in the layout so it appears on any page; closing it clears the phase. A cancel stays a line in the update group, since the user asked for it.
- **Data encryption** (`state/encryption.ts`, `state/encryption.svelte.ts`, `components/settings/EncryptionGroup`). Off, Allowed and Always on the Wi-Fi and encryption tab of Devices (`NetworkTab`). While the control is disabled, its row says why (`policyBlock`). A raise applies at once and lowering asks first; the backend sets and saves the policy and what this PC requires, and replaces a connection that no longer fits. The form stays, disabled, while that happens and while a connection comes back by itself, so the tab keeps its scroll position. The store outside it keeps the result: a connection that did not come back shows on the page without one, and the next connection clears it. A row offers asking again when this PC stopped asking and the device would encrypt. A device that answers plaintext to a PC requiring encryption gets a notice and **Connect without encryption** in the detail header; `PairDialog` asks the same when pairing.
- **Paired PCs** (`components/devices/SessionTable`), the stored sessions of the protocol. The Paired PCs tab of Devices (`SessionsTab`) shows them for the connected device: short id, last connection, a mark on this PC's row, and revoking one or all others. Forget is local to this PC and says so.
- **Device configuration** (`state/config.ts`, `state/config.svelte.ts`, `components/settings/params.ts`, `ParamRows`, `ConfigActions`). The parameter table comes from the backend (`config_param_specs`); `params.ts` adds only what the UI needs per number: form, immediate or Apply, developer tier, control and label. A test holds it against the vendored `CONFIG_PARAMS.md`. Each camera tile opens `CropPopup` from an icon-only Crop button (the tile's toolbar is icons only and wraps, so a narrow tile keeps it inside); `SettingsPanel` holds the capture and camera forms, and `FlipButtons` and `LedButton` on the tile hold the flips and the IR LED; the Configuration and Wi-Fi and encryption tabs of Devices hold the device forms (`deviceForm.ts`, `FormActions`). A form calls `store.acquire()` while shown, which loads the domain; `CONFIG_CHANGED`, `AG32_REBOOTED`, `CAMERA_TIMING_MARGIN` and a reconnect mark the domain stale, which reloads it now if a form shows it and with the next form otherwise. Camera image parameters are immediate, and only the developer parameters of a camera wait for Apply. What is in effect (`ACTUAL_GAIN`, `ACTUAL_EXPOSURE_US`) shows under the control of its setting, read once a second, and is hidden until the first capture has given it a real value (`isReading`). Immediate values go through `setLive`, one `LatestSender` per target: one request in flight, and newer values for a parameter replace unsent ones. They show over the confirmed value until the answer comes. Apply values wait in a `ConfigDraft`. The Wi-Fi tab asks on the first click of Apply when the Wi-Fi band changed, and `bandWatch` follows the change until the device answers: on the new band, or on the old one if it went back. Leaving a form with edits waiting goes through `UnsavedDialog`, which offers Discard and Apply (Save on the device forms). Developer parameters carry a warning icon and color. The Wi-Fi tab offers **Enter setup mode** for the Wi-Fi credentials, which never travel over the control connection. Forms show what the device answered, since it rounds and clamps. After `INVALID_PARAM`, `INVALID_STATE` or `DENIED` the last confirmed value shows again and `detail` marks the field; after `FAILED` or `TIMEOUT` the domain is read again, since entries may have applied. Stopped-only parameters are blocked unless capture is exactly `stopped`, and `paramBlock` also holds the exposure and flicker rules. On the device forms one **Save** applies and saves on the device, with a toast when it is done. A band change drops the connection, so the other edits are applied and saved before it, the transmit power goes along with the band, and both are saved once `bandWatch` knows how it went: the new band when the device answers on it, the power also when the device went back. After a save that failed, Save stays enabled without edits. The capture forms have no save of their own: the profile is saved with **Save to device**. Draft edits outlast a dropped connection and wait for Apply: a reconnect reloads the store, and an edit the device already holds stops counting. `UnsavedDialog` offers Apply only while connected. `ConfigStore.hasUnsaved` says what changed since the values last matched the boot defaults, as far as this app has seen, and the device forms show it in gold; a save, a change back, or a read that finds the old value ends it, and connecting to another device forgets it.
- **Crop preview** (`CropPopup`, `viewHold`, `ownCapture`). While the crop popup is open, `viewHold` stops the page's camera views from drawing.
- **Camera crop** (`CameraView`, `FramePainter`, `cropEdit.ts`). Per camera, in the UI settings: a rectangle on the 224 frame (center, width, height and an angle turned clockwise). The tile stretches that rectangle onto its canvas, and the tracking models read the same crop (`apply_crop` in `crates/tracking`). Where the rectangle reaches outside the frame, it shows the frame's mean brightness. The device is untouched, and the sensor-window box in the crop popup still shows the sensor's picture, since it works in sensor coordinates. The crop is edited in the popup's stage and fields (see Crop and Tracking crop below).
- **Landmarks** (`LandmarkOverlay`, `state/landmarks.ts`, `api/landmarks.ts`). Over each camera picture that shows the model's input (the tile and the crop popup's model input) an SVG draws the eye outline (points 0 to 5) and the pupil (point 6) in `--info`. The overlay holds the `subscribe_landmarks` subscription while it draws, and redraws when the camera's set changes. The eye tiles carry a toggle for it (`showLandmarks` in the UI settings, one for both eyes).
- **Recording and replay** (`RecordingBar`, developer mode only, under the capture bar). The cameras to record (both eyes by default), the longest recording, Record and Stop, and the recording's time and size; then Loop and **Replay a recording**, which picks a file in the backend's dialog. The status is read every 500 ms while the bar shows. A recording keeps the capture settings the page knows for each recorded camera (window, flips, LED, exposure and gain). While a replay runs the bar shows **Replaying**, and the tiles show the recording.
- **Crop** (`CropPopup`, `cropEdit.ts`, `CropField`). One popup edits the sensor window and the tracking crop on one picture. The stage takes the room the window leaves beside the side column, across and down, and the dialog fits around the two columns, so a wide window leaves no gap between them. The stage is 4:3 and shows the sensor's whole area (Wide 320 × 240, Zoom 2× 640 × 480), or with **Window** a 4:3 view zoomed on the window. Window is offered in Zoom 2× only, since in Wide it would show the same; the stage glides between views (250 ms, none with reduced motion) and jumps when the scale changes. The window is 224 square and carries a **Sensor** tab on its top-left corner, as wide as its text, and a gold border; the tab or the border drags it. The live frame draws inside the window, and the crop sits inside it. Moving the window during capture corrupts frames for a moment, which the client would read as loss, so nothing is sent during a move: the picture freezes under diagonal stripes, and on release (or a short pause of the keys) `set_capture_restarting` stops capture, sets the window and starts capture again. A click without a drag sends nothing. With capture stopped **Click to preview** starts capture; closing stops it only if the popup started it. Changing the scale takes the same path with the centred window, **Reset window** centres it without saving, and **Discard**, the X, Esc or an outside click restores the values from opening, including the scale. The popup closes last, and ignores closing while a scale change or save runs. If the restore fails it stays open and says so, and closing again leaves the values as they are.
- **Tracking crop** (`CropPopup`, `cropEdit.ts`, `FramePainter`, `FlipButtons`). The crop is a rectangle drawn over the window on the stage: the area outside it inside the window is dimmed, and the outline carries eight handles (corners and edge midpoints) and a round turn knob above the top edge. The body moves the rectangle, a handle resizes it from the opposite side, and the turn knob turns it (Shift snaps to 15° steps); handles keep their size on screen. The body is focusable: arrow keys move it one frame pixel, Shift eight. A key under the stage says which part of the box does what. The right column puts an example beside what the model reads (`FramePainter` with the same crop, on a 224 canvas), with what to look for under them (rings rather than check marks, since nothing checks it), so the user makes the one look like the other. The example (`CropExample`) is a rendered eye or face, never a recording: its frames lie side by side in one WebP file, and CSS steps through them. The eye looks from side to side, which shows what level means, and the mouth opens; the right eye is the left one mirrored. Under it are the IR LED and, folded under **Fine adjustment**, five `CropField`s for centre, size and angle (arrow keys step by one, Shift by ten), **Reset crop** and the two flips, which a tracker put together as designed does not need. A new PC starts with the whole frame turned upright (`DEFAULT_CROPS`: 90° for the left eye and the face, -90° for the right eye), since the cameras sit on their side in the headset, and **Reset crop** goes back to that. Each edit is committed when the pointer is released, the keys pause or a field commits, so the models read it while the popup is open. **Discard** restores the crop from opening along with the window, and **Save** makes the current crop the one a later Discard goes back to. Crop editing works whether or not a device is connected.

## 7. Rendering path

The path from a received frame to the screen is:

1. The Tauri channel delivers an `ArrayBuffer`. `parseFrame` builds a `FrameMessage` whose pixels are a view into that buffer.
2. `pushFrame` stores it as the stream's latest frame, and marks it fresh.
3. Each `CameraView` runs a `requestAnimationFrame` loop while mounted. Every tick calls its reader's `next()`. If nothing is fresh, the tick returns at once.
4. For a new frame, `grayToRgba(frame.pixels, image.data)` writes RGBA in place. Each gray value is copied into R, G and B, and alpha is 255.
5. `putImageData` draws the 224 x 224 image onto the canvas. Only then are `epoch` and `frameIndex` updated, so the caption shows the frame that is on screen.

The `ImageData` is created once per canvas mount, in the `$effect`, and reused for every frame. The canvas backing store is 224 x 224, and CSS scales it to 448 x 448 with `image-rendering: pixelated`, so each source pixel becomes a 2 x 2 block without smoothing. The loop cancels its animation frame when the effect is torn down.

## 8. Tests and commands

### 8.1 Unit tests

The tests cover the pure modules and the stores. Vitest picks them up from `src/**/*.test.ts` (`include` in [`vite.config.js`](../vite.config.js)). None of them needs a Tauri runtime: the frames test mocks `@tauri-apps/api/core`.

| File | Properties checked |
| --- | --- |
| [`src/lib/api/frames.test.ts`](../src/lib/api/frames.test.ts) | Header fields come from the documented offsets and byte order; pixels are a zero-copy view at offset 12 of the same buffer; a u64 above 2^53 stays exact; epoch uses all 16 bits; any size other than 50 188 bytes is rejected (four sizes). |
| [`src/lib/render.test.ts`](../src/lib/render.test.ts) | Gray expands to opaque RGBA; only the source pixels are written, so a larger reused buffer keeps its other bytes; a too-small destination throws. |
| [`src/lib/state/log.test.ts`](../src/lib/state/log.test.ts) | Lines keep arrival order below capacity; the oldest lines are dropped past capacity; the default capacity is 500; the input is not mutated. |
| [`src/lib/state/reducer.test.ts`](../src/lib/state/reducer.test.ts) | Each event type changes only its own field; the log is bounded at 500 with the newest line last; JSON-shaped events parse into the typed values; `captureAvailability` disables everything when not connected and offers Start, Stop and Restart as in section 4.2. |

The M8 additions, all pure:

| File | Properties checked |
| --- | --- |
| `src/lib/i18n.test.ts` | Every Korean message key also exists in English. |
| `src/lib/state/settings.test.ts` | The font scale is clamped to 0.85–1.3 and unknown locales fall back to English. |
| `src/lib/state/status.test.ts` | Device badges and the session card follow the session state, including a device that another PC holds. The camera warning names its reason and ends with the session. |
| `src/lib/components/shell/nav.test.ts` | A rail row matches its own path and anything below it, but not a sibling that only shares the prefix. |
| `src/lib/components/devices/devices.test.ts` | The selected card survives list changes or falls back to the connected device, then the first; short ids keep 8 characters; last-seen times read as words, and a future timestamp reads as now. |
| `src/lib/components/settings/{sections,faults}.test.ts` | Only listed section slugs are accepted and the default is one of them; every fault preset is complete and within 0..1. |
| `src/lib/debounce.test.ts` | A burst runs once with the latest arguments; flush runs a pending call once; cancel drops it. |

The M9 additions, all pure:

| File | Properties checked |
| --- | --- |
| `src/lib/state/calibration.test.ts` | The defaults, `applyEdit` (including the resets), the range text, `findItem`, `effectiveFilter` and the action keys behave as the Rust side does. |
| `src/lib/calibration/labels.test.ts` | A known key gives its message and anything else is shown as written. |
| `src/lib/calibration/wrap.test.ts` | Wrapped lines keep every word in order, fit the width and come out even. |
| `src/lib/components/calibration/curve-edit.test.ts` | Curve points are inserted, moved, removed and nudged while keeping order, the minimum gap and the two ends. |
| `src/lib/state/preview.test.ts` | Previews of one target collapse to the newest, other targets are kept, and a cancelled target is forgotten. |
| `src/lib/components/calibration/range-edit.test.ts` | Range bar handles snap to the step grid, never cross, and the nearest one is picked; typed text parses. |
| `src/lib/components/calibration/live.test.ts` | The live values of an axis are found only for the watched item. |

The Workbench redesign adds these, also pure:

| File | Properties checked |
| --- | --- |
| `src/lib/ui/splitter.test.ts` | A dragged or remembered size stays within its limits and collapses below the threshold. |
| `src/lib/ui/numeric.test.ts` | Typed numbers parse and clamp, and a slider's field reads its format back. |
| `src/lib/state/toast.test.ts` | New toasts go last, a repeat replaces the one showing, and the oldest drop beyond the limit. |
| `src/lib/state/toast.store.test.ts` | News leaves by itself and an error does not, and a toast under the pointer stays and then has its full time again. |
| `src/lib/ui/hold.test.ts` | A short press does not repeat, and a held button repeats until it is let go. |
| `src/lib/components/tracking/{panelParams,targets}.test.ts` | Every ordinary camera parameter is in exactly one place (the panel or the tile), developer rows stay apart, Reset leaves out what cannot be written, and targets map to cameras both ways. |
| `src/lib/components/tracking/cropEdit.test.ts` | Angles wrap into (-180, 180], corners follow the turn, a resize keeps the opposite edge, a side stays in range, the turn snaps, a crop is clamped and rounded to a tenth, Window view is centred on the window and falls back to the whole area in Wide (which has no Window view), and the window's place on the stage is a percentage of it. |
| `src/lib/state/landmarks.test.ts` | The landmark subscription runs once while any view holds it and ends with the last; a change replaces a camera's points, and releasing forgets them. |
| `src/lib/state/avatarFeed.test.ts` | The preview subscription runs once while any view holds it, ends with the last, and keeps no values afterwards. |
| `src/lib/avatar/{mapping,rig,orbit}.test.ts` | Values become shapes and eye angles, with a missing value at rest, and ease; eye bones turn the right way and shapes are found ignoring case; the mouse view turns, shifts and zooms within limits. |
| `src/lib/components/calibration/first-item.test.ts` | The bare calibration address opens the item shown last while the layout has it, else the first item of the first group that has one. |

The stores that talk to the backend are tested with the commands mocked:

| File | Properties checked |
| --- | --- |
| `src/lib/state/settings.store.test.ts` | Settings are saved one after another with the newest values, a late answer never takes back a newer change, and a failed save does not stop the next. |
| `src/lib/state/tracking.store.test.ts` | A failed action or poll shows its error, a calibration swap is announced once, and a poll that an action overtook is dropped. |

The onboarding work adds:

| File | Properties checked |
| --- | --- |
| `src/lib/tutorial/{steps,bubbles,setup}.test.ts` | What finishes each step and what does not, the next step after skipped ones, which instruction is next (inside a dialog before the button behind it, camera after camera), and which devices the setup guide counts as found. |
| `src/lib/tutorial/spotlight.test.ts` | The words stay in the window, off their target and off what else is lit while there is room; the arrow ends outside the target and never crosses the words. |
| `src/lib/state/tutorial.store.test.ts` | The tutorial goes on after a restart, opens each step with its screen, changes the page only when the user starts, waits for SteamVR where a step needs it, and asks before it stops. |
| `src/lib/state/firstRun.store.test.ts` | A new user is welcomed in the language of the PC and goes on to the setup guide, a PC in use sees only the notice, and a newer notice comes back. |
| `src/lib/guides.test.ts` | The guides have the same parts, points and links in every language, and link only to what the app may open. The safety notice claims no compliance with a standard. |
| `src/lib/notices.test.ts` | Every included file has a licence, an address and a text, and those of the DLLs equal what the build fetched. |

`pnpm test` runs 553 test cases in 60 files.

### 8.2 Commands

Run these from the repository root. The scripts are in [`package.json`](../package.json).

| Command | What it runs | Notes |
| --- | --- | --- |
| `pnpm check` | `svelte-kit sync`, then `svelte-check` with `tsconfig.json` | Type and Svelte checks. `check:watch` keeps it running. |
| `pnpm test` | `vitest run` | The test files in section 8.1. |
| `pnpm build` | `vite build` | Static build into the adapter output. Tauri runs it before a release build. |
| `pnpm notices` | `scripts/gen_notices.mjs` | Writes the licences of the crates and packages for an installer. `pnpm tauri build` runs it by itself. |
| `pnpm format:check` | `prettier --check "src/**/*.{ts,svelte}"` | Formatting only. `pnpm format` writes the fixes. |

Formatting follows [`.prettierrc`](../.prettierrc): four-space indent, no semicolons, single quotes, no trailing commas, `arrowParens: avoid`, print width 130, LF line endings, and the Svelte plugin for `.svelte` files.

### 8.3 Running the app

The UI calls Tauri commands, so it must run inside the Tauri window. A plain browser tab has no backend.

- **Real backend:** `pnpm tauri dev`. The simulator controls in Settings > Developer are hidden, because `embeddedSim` is false in this build.
- **With the embedded simulator:** `pnpm tauri:dev:sim`, which runs `tauri dev --features embedded-sim`. The controls appear, and the three `sim` commands are registered.

- **Browser mock (dev only):** run `pnpm dev` and open http://localhost:1420/ in a browser. Outside Tauri the layout installs a fake backend from `src/lib/mock/` (three devices, live synthetic frames and stats, and a calibration backend that reads the default layout from `crates/calib/schema`; it is not part of production builds).
- **Mock scenarios:** add `?mock=empty` (no devices), `?mock=fail` (the client did not start), `?mock=slow` (every command delayed, to see the splash screen), `?mock=first` (a new PC: no device until a search, LEDs off, SteamVR not running), `?mock=first-novr` (the same without SteamVR), `?mock=notice` (a PC in use that has not confirmed the safety notice), `?mock=update` (GitHub has newer versions of the app, the firmware and the eye model; the last shows once a LEAP model is imported) or `?mock=offline` (GitHub does not answer).

A typical simulator session, from [`app-backend.md` section 10.6](app-backend.md#106-embedded-simulator-embedded-sim-feature):

1. In Settings > Developer, press **Start simulator**. Copy the key that appears.
2. On Devices, press **Search again**, select `lunatrack-sim`, press **Pair...** and paste the key. Pair needs the device to be discovered first.
3. Press **Connect**, then **Start** on Tracking.
4. Optionally, pick a fault preset or fine-tune the sliders in Settings > Developer while capture runs.

## 9. Known limitations and follow-ups

- **No event replay and no lag signal.** Events missed before the listener attaches, or lost after a `Lagged` gap on the Rust side, are not recovered by the UI. The only recovery is a reload. The UI shows no warning when events were lost. A follow-up could show a warning, or re-read snapshots after a lag notice.
- **Frame subscription teardown is best effort.** The page's cleanup calls `unsubscribeFrames()` (when it had subscribed) and ignores a failure, since the Rust side also forgets the channel of a vanished webview.
- **The key is cleared before the pair attempt.** `submitPair` empties the key field first, whatever the outcome, so the user must retype it after a failure. This avoids keeping the secret in state longer than needed, but it costs a retype.
- **The key is held in component state while typed.** It lives in a plain `$state` string until the attempt starts. It is not stored or logged by the frontend.
- **Simulator key is not paired automatically.** `SimulatorGroup` shows the key, and the user pairs by hand. This is deliberate for now, since it keeps the panels independent.
- **Item layout icons are not shown.** The calibration layout still carries an icon per item; the list column's rows show only the name and chips.
- **A device status reading is a snapshot.** `DeviceStatusGroup` shows the answer to the read on opening or the last **Refresh**, and does not refresh by itself.
- **Drag direction with flips on is unchecked.** With `FLIP_X` or `FLIP_Y` on, the box may move against the picture. This needs a bench check.
- **Factory defaults have no control.** `RESET` stays out of the UI.
- **A session row cannot say whose it is.** The device stores no PC names, only ids and idle times.
- **Fps is a UI-side count.** It counts frames that reached the page, and replaced frames count as received even if they were never drawn. It does not match the backend's `decodeFps`. The stats panel is the place for backend figures.
- **Fault inputs are not range-checked in code.** Limits come only from the HTML `min` and `max` attributes. `SimFaults` types every field as required, but the Rust side reads them as optional.
- **Log rows are keyed by index.** `LogGroup` uses `(i)` as the key, so each append re-renders the visible rows. The log is capped at 500, so this is acceptable for now. Keying by a sequence number would avoid it.
- **Camera loops run continuously.** Each `CameraView` runs a `requestAnimationFrame` loop while mounted, even when no frames arrive. The per-tick cost is one check, but the loop is never paused.
- **Styled since M8, but no automated GUI test.** The pages were reviewed by hand in the Tauri window against the embedded simulator (section 8.3) and in the browser mock; nothing checks the rendered UI automatically.
