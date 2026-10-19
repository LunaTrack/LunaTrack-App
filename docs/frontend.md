# Svelte frontend: code review notes (M6)

A reviewer's guide to the Svelte 5 frontend in [`src/`](../src): the API layer, the state stores, the components and the one route. It is checked against the source and the unit tests. The Tauri side it calls is described in [`app-backend.md`](app-backend.md), whose section 10 is the IPC contract this frontend implements. Sections 10.3 and 10.4 there are the reference for events and frames.

## 1. Overview and scope

The M6 milestone delivers a functional frontend and nothing more.

- **Functional, unstyled.** The UI is plain HTML with the default browser styling, plus three small inline `<style>` blocks (page layout, the camera canvas and the log scroller). Visual design is deferred to a later milestone.
- **Covers the whole control surface.** Build and startup status, network addresses, devices (probe, pair, connect, disconnect, forget, auto-connect), session and capture control, the embedded simulator, three camera views, statistics and a log.
- **Unit tests only.** The five test files cover the pure logic (parsing, rendering, log bounding, rate metering, the reducer). **No GUI test was done** for this milestone: the components have not been driven in the Tauri window, and no end-to-end run against the simulator is recorded here.

The app is a SvelteKit SPA with `ssr = false` and `adapter-static` (see [`src/routes/+layout.ts`](../src/routes/+layout.ts)). It runs inside the Tauri webview; every backend call goes through `@tauri-apps/api`.

## 2. Layout of `src/`

| Path | Role |
| --- | --- |
| [`src/routes/+page.svelte`](../src/routes/+page.svelte) | The only page. Owns startup and the event and frame wiring, and composes the panels. |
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
| [`src/lib/state/frames.svelte.ts`](../src/lib/state/frames.svelte.ts) | Latest-frame buffers per stream (not reactive), and the per-second UI frame rate. |
| [`src/lib/state/rate.ts`](../src/lib/state/rate.ts) | `RateMeter`: events per second over successive windows. |
| [`src/lib/state/action.svelte.ts`](../src/lib/state/action.svelte.ts) | `Action`: pending and error state for one user action. |
| [`src/lib/render.ts`](../src/lib/render.ts) | `grayToRgba`: expands grayscale pixels into a reused RGBA buffer. |
| [`src/lib/components/`](../src/lib/components) | Panels and the camera view (section 6). |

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

`captureAvailability(state)` decides which capture buttons are enabled. It is the only place that encodes this rule, and both the tests and [`SessionPanel.svelte`](../src/lib/components/SessionPanel.svelte) use it.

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
- `pushFrame(frame)` ignores a stream number of 3 or more, stores the frame as latest, sets `fresh`, and ticks that stream's `RateMeter`. An older frame that was not yet drawn is replaced, so the UI always shows the newest frame.
- `takeFrame(stream)` returns the latest frame once, and null when nothing arrived since the last call.
- `frameRates.fps` is the only reactive value here. `startRateTimer()` samples the three meters once a second and returns a function that stops the timer.

The fps value is therefore the **UI receive rate**: frames that reached this page per second. It is not the backend's `decodeFps` in the statistics panel, and the two can differ.

### 4.7 The rate meter

[`rate.ts`](../src/lib/state/rate.ts) defines `RateMeter`. `tick()` counts one event. `sample(now)` returns the events per second over the closed window, then starts a new window. A zero-length window returns 0, not NaN or Infinity.

### 4.8 The action helper

[`action.svelte.ts`](../src/lib/state/action.svelte.ts) defines `Action`, a per-component helper with reactive `pending` and `error` fields. `run(fn)` does the following:

- If a run is already pending, it returns `undefined` at once. Overlapping runs are refused, not queued.
- Otherwise it sets `pending`, clears `error`, awaits `fn`, and returns the result.
- On a throw it stores the message in `error` and returns `undefined`. It never rethrows.

Every component creates its own `Action`, so one panel's busy state does not block another.

## 5. Startup sequence

[`+page.svelte`](../src/routes/+page.svelte) runs the following in `onMount`. The order matters, and each step has a reason.

1. **Start the rate timer.** `startRateTimer()` runs first, so the fps figures are ready for the first frames.
2. **Build info first.** `app.loadBuildInfo()` is the only command that works when the Rust client did not start. If the call itself fails, its message is shown and the page stops.
3. **Startup-error gate.** If `buildInfo.startupError` is set, the page stops here. The banner and version show, and no other command is sent. Later the template hides every panel (`{#if app.startupError === null}`).
4. **Listen before reading.** `listenClientEvents` is attached before any snapshot is read. An event sent in the gap between the read and the listen would be lost, since events are not replayed. The `disposed` flag is checked here, so a page torn down during the `await` removes its listener at once.
5. **Refresh the snapshots.** `refresh()` calls `client.refresh()` and `app.loadNetworkInfo()` together, and shows the first error in `loadError`.
6. **Subscribe to frames.** `subscribeFrames(pushFrame)` runs last, unless the page was disposed during the refresh. It replaces any earlier subscriber on the Rust side, so a reload always has a live channel.

The cleanup function sets `disposed`, calls the listener's unlisten function, and stops the rate timer. The **Refresh** button calls the same `refresh()` function. It exists because events are not replayed: a missed event, or a `Lagged` warning on the Rust side (see [`app-backend.md` section 10.3](app-backend.md#103-the-client-event-event)), leaves the UI stale until the snapshots are read again. The button is hidden when the client failed to start, and disabled while a refresh runs. It does not re-subscribe to frames.

## 6. Components

Each component reads the stores directly. The page passes only `stream` to the camera views.

- **`StartupBanner.svelte`** shows an alert with the startup error, and says that device commands stay unavailable until the app restarts. It renders nothing when there is no error.
- **`DevicesPanel.svelte`** lists all known devices in a table and holds the Probe button. Pair is enabled for a discovered device and opens an inline password-type form for the key. Connect needs a paired, disconnected device, Disconnect a connected one, and Forget a paired one (after a `confirm()`). The auto-connect checkbox is enabled only for paired devices. The key is cleared as soon as the pair attempt starts (section 9).
- **`SessionPanel.svelte`** shows the session state as text (`connected (capture running, epoch 3)`, `recovering (reason)`, or the bare kind), the device name and id, and the Start, Stop, Restart and Get status buttons. The buttons follow `captureAvailability` (section 4.2). The panel also shows the network addresses from `app.networkInfo`, and the raw status as hex.
- **`DevSimPanel.svelte`** renders only when `buildInfo.embeddedSim` is true. It starts and stops the embedded simulator (an empty key means a generated one), and shows the returned key with a Copy button and the control address. Its form sends all six rate fields and the silent flag through `setSimFaults`. The simulator's key is not paired automatically: the user copies it into the Pair form of the devices table.
- **`CameraView.svelte`** shows one camera (section 7). It has a canvas labelled `Camera N`, and a caption with the epoch, frame index and UI fps.
- **`StatsPanel.svelte`** shows the per-stream table (records per second, losses, duplicates, stale, decoded and discarded counts, window counts, `decodeFps`, forwarded and superseded) and the control figures (ping RTT, restarts, last restart reason, bad and foreign datagrams). It shows a placeholder until the first `stats` event or refresh.
- **`LogPanel.svelte`** shows the log with time, level and message, a count, and a Clear button. It scrolls to the newest line only when the user is already near the bottom (within 24 px), so reading older lines is not interrupted.

## 7. Rendering path

The path from a received frame to the screen is:

1. The Tauri channel delivers an `ArrayBuffer`. `parseFrame` builds a `FrameMessage` whose pixels are a view into that buffer.
2. `pushFrame` stores it as the stream's latest frame, marks it fresh, and ticks the meter.
3. Each `CameraView` runs a `requestAnimationFrame` loop while mounted. Every tick calls `takeFrame(stream)`. If nothing is fresh, the tick returns at once.
4. For a new frame, `grayToRgba(frame.pixels, image.data)` writes RGBA in place. Each gray value is copied into R, G and B, and alpha is 255.
5. `putImageData` draws the 224 x 224 image onto the canvas. Only then are `epoch` and `frameIndex` updated, so the caption shows the frame that is on screen.

The `ImageData` is created once per canvas mount, in the `$effect`, and reused for every frame. The canvas backing store is 224 x 224, and CSS scales it to 448 x 448 with `image-rendering: pixelated`, so each source pixel becomes a 2 x 2 block without smoothing. The loop cancels its animation frame when the effect is torn down.

## 8. Tests and commands

### 8.1 Unit tests

The five test files cover the pure modules. Vitest picks them up from `src/**/*.test.ts` (`include` in [`vite.config.js`](../vite.config.js)). None of them needs a Tauri runtime: the frames test mocks `@tauri-apps/api/core`.

| File | Properties checked |
| --- | --- |
| [`src/lib/api/frames.test.ts`](../src/lib/api/frames.test.ts) | Header fields come from the documented offsets and byte order; pixels are a zero-copy view at offset 12 of the same buffer; a u64 above 2^53 stays exact; epoch uses all 16 bits; any size other than 50 188 bytes is rejected (four sizes). |
| [`src/lib/render.test.ts`](../src/lib/render.test.ts) | Gray expands to opaque RGBA; only the source pixels are written, so a larger reused buffer keeps its other bytes; a too-small destination throws. |
| [`src/lib/state/log.test.ts`](../src/lib/state/log.test.ts) | Lines keep arrival order below capacity; the oldest lines are dropped past capacity; the default capacity is 500; the input is not mutated. |
| [`src/lib/state/rate.test.ts`](../src/lib/state/rate.test.ts) | The rate is events per second over the closed window; sampling starts a fresh window; a zero-length window gives 0. |
| [`src/lib/state/reducer.test.ts`](../src/lib/state/reducer.test.ts) | Each event type changes only its own field; the log is bounded at 500 with the newest line last; JSON-shaped events parse into the typed values; `captureAvailability` disables everything when not connected and offers Start, Stop and Restart as in section 4.2. |

The suite has 26 test cases, counted from the source (four of them are the parameterized frame-size cases). That count was not re-run for this document.

### 8.2 Commands

Run these from the repository root. The scripts are in [`package.json`](../package.json).

| Command | What it runs | Notes |
| --- | --- | --- |
| `pnpm check` | `svelte-kit sync`, then `svelte-check` with `tsconfig.json` | Type and Svelte checks. `check:watch` keeps it running. |
| `pnpm test` | `vitest run` | The five files in section 8.1. |
| `pnpm build` | `vite build` | Static build into the adapter output. Tauri runs it before a release build. |
| `pnpm format:check` | `prettier --check "src/**/*.{ts,svelte}"` | Formatting only. `pnpm format` writes the fixes. |

Formatting follows [`.prettierrc`](../.prettierrc): four-space indent, no semicolons, single quotes, no trailing commas, `arrowParens: avoid`, print width 130, LF line endings, and the Svelte plugin for `.svelte` files.

### 8.3 Running the app

The UI calls Tauri commands, so it must run inside the Tauri window. A plain browser tab has no backend.

- **Real backend:** `pnpm tauri dev`. The Dev Sim panel is hidden, because `embeddedSim` is false in this build.
- **With the embedded simulator:** `pnpm tauri:dev:sim`, which runs `tauri dev --features embedded-sim`. The panel appears, and the three `sim` commands are registered.

- **Browser mock (dev only):** run `pnpm dev` and open http://localhost:1420/ in a browser. Outside Tauri the layout installs a fake backend from `src/lib/mock/` (three devices, live synthetic frames and stats; it is not part of production builds).
- **Mock scenarios:** add `?mock=empty` (no devices), `?mock=fail` (the client did not start) or `?mock=slow` (every command delayed, to see the splash screen).

A typical simulator session, from [`app-backend.md` section 10.6](app-backend.md#106-embedded-simulator-embedded-sim-feature):

1. In the Dev Sim panel, press **Start sim**. Copy the key that appears.
2. In the Devices panel, press **Probe**, then **Pair** on the `facial-sim` row, and paste the key. Pair needs the device to be discovered first.
3. Press **Connect** on the device, then **Start** in the Session panel.
4. Optionally, use the Dev Sim fault form, then **Apply**, to inject faults while capture runs.

## 9. Known limitations and follow-ups

- **No event replay and no lag signal.** Events missed before the listener attaches, or lost after a `Lagged` gap on the Rust side, are not recovered by the UI. The only recovery is the Refresh button (or a reload). The UI shows no warning when events were lost. A follow-up could show a warning, or re-read snapshots after a lag notice.
- **Frame subscription teardown is best effort.** The page's cleanup calls `unsubscribeFrames()` (when it had subscribed) and ignores a failure, since the Rust side also forgets the channel of a vanished webview.
- **The key is cleared before the pair attempt.** `submitPair` empties the key field first, whatever the outcome, so the user must retype it after a failure. This avoids keeping the secret in state longer than needed, but it costs a retype.
- **The key is held in component state while typed.** It lives in a plain `$state` string until the attempt starts. It is not stored or logged by the frontend.
- **Simulator key is not paired automatically.** `DevSimPanel` shows the key, and the user pairs by hand. This is deliberate for now, since it keeps the panels independent.
- **Fps is a UI-side count.** It counts frames that reached the page, and replaced frames count as received even if they were never drawn. It does not match the backend's `decodeFps`. The stats panel is the place for backend figures.
- **Fault inputs are not range-checked in code.** Limits come only from the HTML `min` and `max` attributes. `SimFaults` types every field as required, but the Rust side reads them as optional.
- **Log rows are keyed by index.** `LogPanel` uses `(i)` as the key, so each append re-renders the visible rows. The log is capped at 500, so this is acceptable for now. Keying by a sequence number would avoid it.
- **Camera loops run continuously.** Each `CameraView` runs a `requestAnimationFrame` loop while mounted, even when no frames arrive. The per-tick cost is one check, but the loop is never paused.
- **No styling, no GUI test.** Visual design is deferred, and the components have not been driven in the Tauri window. The first end-to-end check should be the simulator session in section 8.3.
