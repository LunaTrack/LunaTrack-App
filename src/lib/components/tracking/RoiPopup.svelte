<script lang="ts">
    import { FRAME_SIDE } from '$lib/api/frames'
    import { CP } from '$lib/components/settings/params'
    import { m } from '$lib/paraglide/messages'
    import { grayToRgba } from '$lib/render'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, clampRoi, roiArea, roiCentre, ROI_SIDE, skipRowsY, TARGET_GLOBAL } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'
    import { FrameReader, viewHold } from '$lib/state/frames.svelte'
    import { OwnCapture } from '$lib/state/ownCapture.svelte'
    import { cameraWarning, leftOutLabel } from '$lib/state/status'
    import { Button, Dialog, Segmented } from '$lib/ui'
    import { frameRateKeys, roiItems } from './panelParams'

    let { camera, title, open = $bindable() }: { camera: number; title: string; open: boolean } = $props()

    /** Without a frame for this long while capture runs, the popup says so. */
    const NO_FRAME_MS = 2000

    /** A picture older than this no longer counts as live. */
    const STALE_MS = 1000

    /** How soon a failed read of the opening values is tried again. */
    const READ_RETRY_MS = 1000

    /** Arrow keys apply after this pause, so holding one does not restart capture for every pixel. */
    const KEY_SETTLE_MS = 400

    /** Width of the largest area; the stage shows it at this size if it fits. */
    const STAGE_WIDTH = 640

    const store = config.capture
    const own = new OwnCapture()

    // The values to go back to on Discard, known once the first read succeeded.
    let opening = $state.raw<{ scale: number; x: number; y: number } | null>(null)

    // A failed restore keeps the popup open once, so the user sees it; a device that keeps refusing must not trap them.
    let giveUp = $state(false)

    let busy = $state(false)
    let previewError = $state<string | null>(null)
    let noFrame = $state(false)
    let live = $state(false)

    // Where the box is while a move has not reached the device.
    let moving = $state.raw<{ x: number; y: number } | null>(null)

    // The picture in the box is the old one, until the first frame of the new window.
    let stale = $state(false)

    // Plain: only the draw loop reads it. Frames that arrive during a move would show the old window at the new place.
    let holdFrames = false
    let keyTimer: ReturnType<typeof setTimeout> | undefined

    let stageWidth = $state(STAGE_WIDTH)
    let canvas: HTMLCanvasElement | undefined = $state()

    const capture = $derived(captureOf(client.session))
    const scale = $derived(store.numeric(CP.ROI_SCALE, camera))
    const x = $derived(store.numeric(CP.ROI_X, camera))
    const area = $derived(roiArea(scale))
    const zoom = $derived(Math.min(stageWidth / STAGE_WIDTH, 1))
    const turboCamera = $derived(
        store.numeric(CP.TURBO_ENABLE, TARGET_GLOBAL) !== 0 && store.numeric(CP.FPS_TARGET, camera) !== 0
    )

    // With rows skipped the sensor takes the window top only up to 12, on an even row.
    const skipRows = $derived(store.numeric(CP.READOUT_MODE, camera) === 2)
    // The device keeps the stored ROI_Y and uses the snapped row; show the row in use.
    const y = $derived(skipRows ? skipRowsY(store.numeric(CP.ROI_Y, camera)) : store.numeric(CP.ROI_Y, camera))
    const boxX = $derived(moving?.x ?? x)
    const boxY = $derived(moving?.y ?? y)
    const warning = $derived(cameraWarning(client.stats?.streams[camera] ?? null, client.session))

    const problem = $derived(
        previewError ?? own.error ?? (warning !== null ? leftOutLabel(warning) : noFrame ? m.config_roi_no_frame() : null)
    )

    $effect(() => viewHold.hold())

    $effect(() => {
        const release = store.acquire()
        let ended = false

        void readOpening(() => ended)

        return () => {
            ended = true
            release()
        }
    })

    /** Read the triple fresh, since Discard must restore what the device has now. Older values would not do. */
    async function readOpening(ended: () => boolean) {
        while (!ended()) {
            const read = await store.refresh([
                { param: CP.ROI_SCALE, target: camera },
                { param: CP.ROI_X, target: camera },
                { param: CP.ROI_Y, target: camera }
            ])

            if (ended()) return

            if (read) {
                opening = currentWindow()

                return
            }

            await new Promise(resolve => setTimeout(resolve, READ_RETRY_MS))
        }
    }

    function currentWindow() {
        return {
            scale: store.numeric(CP.ROI_SCALE, camera),
            x: store.numeric(CP.ROI_X, camera),
            y: store.numeric(CP.ROI_Y, camera)
        }
    }

    // Draws frames into the box, and notices when none come while capture runs.
    $effect(() => {
        const ctx = canvas?.getContext('2d')
        if (!ctx) return

        const image = ctx.createImageData(FRAME_SIDE, FRAME_SIDE)
        const reader = new FrameReader(camera)
        let handle = 0
        let lastFrame = performance.now()
        let lastPicture = lastFrame

        const draw = () => {
            handle = requestAnimationFrame(draw)

            const now = performance.now()
            const frame = reader.next()

            if (holdFrames) {
                lastFrame = now
                lastPicture = now

                return
            }

            if (frame === null) {
                if (capture !== 'running') {
                    lastFrame = now
                    noFrame = false
                    stale = false
                }

                // The picture goes on its own clock: with capture stopped a frame is not missed, but it is still old.
                if (live && !stale && now - lastPicture > STALE_MS) live = false

                if (now - lastFrame > NO_FRAME_MS) {
                    noFrame = true
                    stale = false
                }

                return
            }

            grayToRgba(frame.pixels, image.data)
            ctx.putImageData(image, 0, 0)

            lastFrame = now
            lastPicture = now
            live = true
            noFrame = false
            stale = false
        }
        handle = requestAnimationFrame(draw)

        return () => {
            cancelAnimationFrame(handle)
            clearTimeout(keyTimer)
        }
    })

    async function preview() {
        busy = true
        previewError = null

        await own.start()

        busy = false
    }

    /** The picture freezes, darkened, from the first movement until the new window shows. */
    function beginMove() {
        holdFrames = true
        stale = true
    }

    /** Send a window with its scale, then read the figures the scale moves: the frame rate and how the sensor is read. */
    async function setWindow(nextScale: number, nextX: number, nextY: number) {
        const failure = await store.setRestarting(roiItems(camera, nextScale, nextX, nextY))

        await store.refresh(frameRateKeys([camera]))

        return failure
    }

    /**
     * Apply a window. The sensor corrupts frames when its window moves during capture, which reads as loss, so capture
     * stops around the change: the same request as a scale change, and the new epoch starts the loss count afresh.
     */
    async function applyWindow(nextScale: number, nextX: number, nextY: number) {
        busy = true
        beginMove()

        const failure = await setWindow(nextScale, nextX, nextY)

        moving = null
        holdFrames = false
        busy = false

        if (failure !== null) stale = false

        return failure
    }

    function moveBox(nextX: number, nextY: number) {
        const clamped = clampRoi(scale, nextX, nextY)
        const next = skipRows ? { x: clamped.x, y: skipRowsY(clamped.y) } : clamped

        if (next.x === boxX && next.y === boxY) return

        beginMove()
        moving = next
    }

    let drag: { pointerX: number; pointerY: number; x: number; y: number } | null = null

    function dragStart(event: PointerEvent) {
        if (busy || opening === null) return

        // The drag takes over from a key move still waiting to go out.
        clearTimeout(keyTimer)

        ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
        drag = { pointerX: event.clientX, pointerY: event.clientY, x: boxX, y: boxY }
    }

    function dragMove(event: PointerEvent) {
        if (drag === null || busy) return

        moveBox(drag.x + (event.clientX - drag.pointerX) / zoom, drag.y + (event.clientY - drag.pointerY) / zoom)
    }

    function dragEnd() {
        if (drag === null) return

        drag = null

        // A click without a drag changes nothing, and capture keeps running undisturbed.
        if (moving !== null) void applyWindow(scale, moving.x, moving.y)
    }

    function keydown(event: KeyboardEvent) {
        if (busy || opening === null || drag !== null) return

        const step = event.shiftKey ? 8 : 1

        // Rows move in twos while the sensor skips rows, or a step of one would round back to where it was.
        const rowStep = skipRows ? Math.max(step, 2) : step
        const moves: Record<string, [number, number]> = {
            ArrowLeft: [-step, 0],
            ArrowRight: [step, 0],
            ArrowUp: [0, -rowStep],
            ArrowDown: [0, rowStep]
        }
        const move = moves[event.key]
        if (!move) return

        event.preventDefault()
        moveBox(boxX + move[0], boxY + move[1])

        clearTimeout(keyTimer)
        keyTimer = setTimeout(() => {
            if (moving !== null) void applyWindow(scale, moving.x, moving.y)
        }, KEY_SETTLE_MS)
    }

    async function changeScale(next: number) {
        if (next === scale) return

        clearTimeout(keyTimer)

        const centre = roiCentre(next)
        await applyWindow(next, centre.x, centre.y)
    }

    function reset() {
        clearTimeout(keyTimer)

        const centre = roiCentre(scale)

        if (centre.x !== boxX || centre.y !== boxY || moving !== null) void applyWindow(scale, centre.x, centre.y)
    }

    /** Close, stopping capture if this popup is what started it. */
    async function leave() {
        const failure = await own.stop()

        if (failure !== null && !giveUp) {
            giveUp = true
            busy = false

            return
        }

        open = false
    }

    async function save() {
        clearTimeout(keyTimer)

        // Arrow keys may have left a move that has not gone out yet.
        if (moving !== null && (await applyWindow(scale, moving.x, moving.y)) !== null) return

        busy = true

        // Naming one of the three persists all of them.
        const failure = await store.save([{ param: CP.ROI_X, target: camera }])

        if (failure !== null) {
            busy = false

            return
        }

        // These are now what a later Discard goes back to, if stopping capture keeps the popup open.
        opening = currentWindow()

        await leave()
    }

    /**
     * Restore the values from opening and close; also what closing any other way means. Ignored while another operation
     * runs: closing under a change or a save could not tell what to restore.
     */
    async function discard() {
        if (busy) return

        busy = true

        clearTimeout(keyTimer)
        moving = null
        holdFrames = false
        stale = false

        // Without a connection there is nothing to restore, and the popup must still close.
        const to = capture === null ? null : opening
        const changed = to !== null && (scale !== to.scale || x !== to.x || y !== to.y)
        const failure = changed ? await setWindow(to.scale, to.x, to.y) : null

        if (failure !== null && !giveUp) {
            giveUp = true
            busy = false

            return
        }

        await leave()
    }
</script>

<!-- Closing goes through Discard, so the popup stays until the old values are back -->
<Dialog
    wide
    bind:open={() => open, next => (next ? (open = true) : void discard())}
    title={m.config_roi_title({ camera: title })}
>
    <div class="form">
        <div class="row">
            <Segmented
                bind:value={() => String(scale), next => void changeScale(Number(next))}
                disabled={busy || opening === null || (capture !== 'stopped' && capture !== 'running')}
                aria-label={m.config_roi_scale()}
                options={[
                    { value: '0', label: m.config_roi_scale_wide() },
                    { value: '1', label: m.config_roi_scale_zoom() }
                ]}
            />

            <span class="num reading">{m.config_roi_position({ x: boxX, y: boxY })}</span>
        </div>

        {#if turboCamera}
            <p class="hint">{m.config_roi_turbo_note()}</p>
        {/if}

        {#if skipRows}
            <p class="hint">{m.config_roi_skip_rows_note()}</p>
        {/if}

        <div class="stage" bind:clientWidth={stageWidth}>
            <div class="area" style:width="{area.width * zoom}px" style:height="{area.height * zoom}px">
                <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
                <div
                    class="box"
                    class:stale
                    role="application"
                    tabindex="0"
                    aria-label={m.config_roi_box()}
                    style:left="{boxX * zoom}px"
                    style:top="{boxY * zoom}px"
                    style:width="{ROI_SIDE * zoom}px"
                    style:height="{ROI_SIDE * zoom}px"
                    onpointerdown={dragStart}
                    onpointermove={dragMove}
                    onpointerup={dragEnd}
                    onpointercancel={dragEnd}
                    onkeydown={keydown}
                >
                    <canvas bind:this={canvas} width={FRAME_SIDE} height={FRAME_SIDE} class:hidden={!live}></canvas>

                    {#if !live}
                        <button
                            type="button"
                            class="preview"
                            disabled={busy || capture !== 'stopped'}
                            onpointerdown={event => event.stopPropagation()}
                            onclick={preview}
                        >
                            {m.config_roi_preview()}
                        </button>
                    {/if}
                </div>
            </div>
        </div>

        {#if problem !== null}
            <p class="error" role="alert">{problem}</p>
        {/if}

        {#if store.error !== null}
            <p class="error" role="alert">{store.error.text}</p>
        {/if}

        {#if giveUp}
            <p class="error" role="alert">{m.config_roi_close_again()}</p>
        {/if}

        <div class="buttons">
            <Button disabled={busy || opening === null} onclick={reset}>{m.config_roi_reset()}</Button>
            <Button variant="secondary" disabled={busy} onclick={discard}>{m.config_roi_discard()}</Button>
            <Button variant="primary" disabled={busy || opening === null} onclick={save}>{m.config_roi_save()}</Button>
        </div>
    </div>
</Dialog>

<style>
    /* minmax(0, ...) throughout: the stage's width decides the zoom, so its content must not be able to widen it */
    .form {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        gap: var(--s-3);
        color: var(--ink);
    }

    .row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
    }

    .reading {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .hint {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .stage {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        justify-items: center;
        overflow: hidden;
    }

    .area {
        position: relative;
        background: var(--twilight);
    }

    .box {
        position: absolute;
        background: #000;
        outline: 2px solid var(--bad);
        cursor: move;
        touch-action: none;

        &:focus-visible {
            outline-width: 3px;
        }

        &.stale::after {
            content: '';
            position: absolute;
            inset: 0;
            background: repeating-linear-gradient(45deg, rgb(0 0 0 / 0.6) 0 0.5rem, rgb(0 0 0 / 0.35) 0.5rem 1rem);
            pointer-events: none;
        }
    }

    canvas {
        display: block;
        width: 100%;
        height: 100%;

        &.hidden {
            visibility: hidden;
        }
    }

    .preview {
        position: absolute;
        inset: 0;
        margin: auto;
        width: fit-content;
        height: fit-content;
        padding: var(--s-2) var(--s-3);
        border: 0;
        background: none;
        color: var(--ink);
        font-size: var(--fs-sm);

        &:disabled {
            color: var(--ink-faint);
        }
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    .buttons {
        display: flex;
        justify-content: flex-end;
        gap: var(--s-2);
    }
</style>
