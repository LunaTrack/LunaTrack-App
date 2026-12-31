<script lang="ts">
    import Camera from '@lucide/svelte/icons/camera'
    import Image from '@lucide/svelte/icons/image'
    import Move from '@lucide/svelte/icons/move'
    import RotateCw from '@lucide/svelte/icons/rotate-cw'
    import Scaling from '@lucide/svelte/icons/scaling'
    import { untrack } from 'svelte'
    import { cubicOut } from 'svelte/easing'
    import { Tween } from 'svelte/motion'
    import { FRAME_SIDE } from '$lib/api/frames'
    import type { CameraCrop } from '$lib/api/types'
    import { CP } from '$lib/components/settings/params'
    import Emphasis from '$lib/components/tutorial/Emphasis.svelte'
    import { reducedMotion } from '$lib/motion'
    import { paletteOf } from '$lib/palettes'
    import { m } from '$lib/paraglide/messages'
    import { FramePainter, grayToRgba } from '$lib/render'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, clampRoi, roiArea, roiCentre, ROI_SIDE, skipRowsY, TARGET_GLOBAL } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'
    import { FACE_STREAM, FrameReader, viewHold } from '$lib/state/frames.svelte'
    import { OwnCapture } from '$lib/state/ownCapture.svelte'
    import { cameraWarning, leftOutLabel } from '$lib/state/status'
    import { CROP_SIDE_RANGE, DEFAULT_CROPS } from '$lib/state/settings'
    import { settings } from '$lib/state/settings.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Button, Collapsible, ConfirmButton, Dialog, Segmented, Separator } from '$lib/ui'
    import CropExample from './CropExample.svelte'
    import CropField from './CropField.svelte'
    import {
        clampCrop,
        cropCorners,
        hasWindowView,
        movedCrop,
        resizedCrop,
        stageView,
        toFramePoint,
        turnedCrop,
        windowStyle,
        type StageMode
    } from './cropEdit'
    import FlipButtons from './FlipButtons.svelte'
    import LandmarkOverlay from './LandmarkOverlay.svelte'
    import LedRow from './LedRow.svelte'
    import { frameRateKeys, roiItems } from './panelParams'

    interface Props {
        /** Camera 0 to 2. */
        camera: number
        title: string
        open: boolean
        /** The popup closed with Save. */
        onsaved?: () => void
        /** The popup has faded out after closing. */
        onclosed?: () => void
    }

    let { camera, title, open = $bindable(), onsaved, onclosed }: Props = $props()

    // What is drawn over the pictures is made for dark ones, so a light palette gives way to a dark one there.
    const picturePalette = $derived(paletteOf(settings.value.palette).picture)

    /** Without a frame for this long while capture runs, the popup says so. */
    const NO_FRAME_MS = 2000

    /** A picture older than this no longer counts as live. */
    const STALE_MS = 1000

    /** How soon a failed read of the opening values is tried again. */
    const READ_RETRY_MS = 1000

    /** Arrow keys apply after this pause, so holding one does not restart capture for every pixel. */
    const KEY_SETTLE_MS = 400

    /** How long the stage takes to move between Whole and Window, or to follow the window after it moved. */
    const VIEW_MS = 250

    /** The stage's width until it is measured; the stage is 4:3 and fills the left column. */
    const STAGE_WIDTH = 640

    /** Handles, the turn knob and the Sensor tab keep their size on screen, so they are sized in CSS pixels and divided by the stage's scale. */
    const HANDLE_PX = 6
    const TURN_PX = 6.5

    /** How far the turn knob stands above the top edge. */
    const STEM_PX = 16

    /** The Sensor tab above the window's top-left corner. Its width follows its text, with this much room on each side. */
    const TAB_H_PX = 20
    const TAB_PAD_PX = 8
    const TAB_FONT_PX = 12

    /** The window's border is 2 CSS px, too thin to grab, so an invisible band twice as wide takes the drag. */
    const BORDER_GRAB_PX = 12

    /** The eight handles: four corners and four edge midpoints. The cursor is a rough choice; a turned crop may show a slightly wrong one. */
    const HANDLES: { sx: -1 | 0 | 1; sy: -1 | 0 | 1; cursor: string }[] = [
        { sx: -1, sy: -1, cursor: 'nwse-resize' },
        { sx: 0, sy: -1, cursor: 'ns-resize' },
        { sx: 1, sy: -1, cursor: 'nesw-resize' },
        { sx: 1, sy: 0, cursor: 'ew-resize' },
        { sx: 1, sy: 1, cursor: 'nwse-resize' },
        { sx: 0, sy: 1, cursor: 'ns-resize' },
        { sx: -1, sy: 1, cursor: 'nesw-resize' },
        { sx: -1, sy: 0, cursor: 'ew-resize' }
    ]

    const store = config.capture
    const own = new OwnCapture()

    // Keeps the pattern id unique when more than one popup is mounted
    const uid = $props.id()

    // The values to go back to on Discard, known once the first read succeeded.
    let opening = $state.raw<{ scale: number; x: number; y: number } | null>(null)

    // The tracking crop as it was when the popup opened. Discard goes back to it.
    let openingCrop: CameraCrop = untrack(() => settings.value.cameraCrops[camera])

    // An edit in progress, from the first move of a drag or key until it is committed.
    let draftCrop = $state.raw<CameraCrop | null>(null)

    // What the stage, the fields and the model input show: the edit in progress, else the saved crop.
    const shownCrop = $derived(draftCrop ?? settings.value.cameraCrops[camera])

    // A failed restore keeps the popup open once, so the user sees it; a device that keeps refusing must not trap them.
    let giveUp = $state(false)

    let busy = $state(false)
    let previewError = $state<string | null>(null)
    let noFrame = $state(false)
    let live = $state(false)

    // Where the window is while a move has not reached the device.
    let moving = $state.raw<{ x: number; y: number } | null>(null)

    // The picture in the window is the old one, until the first frame of the new window.
    let stale = $state(false)

    // Whole shows the sensor's whole area; Window zooms in on the crop window.
    let mode = $state<StageMode>('whole')

    // Plain: only the draw loop reads it. Frames that arrive during a move would show the old window at the new place.
    let holdFrames = false
    let keyTimer: ReturnType<typeof setTimeout> | undefined
    let cropKeyTimer: ReturnType<typeof setTimeout> | undefined

    let stageWidth = $state(STAGE_WIDTH)
    let frameCanvas: HTMLCanvasElement | undefined = $state()
    let modelCanvas: HTMLCanvasElement | undefined = $state()
    let overlay: SVGSVGElement | undefined = $state()
    let tabText: SVGTextElement | undefined = $state()
    let tabTextWidth = $state(0)

    const capture = $derived(captureOf(client.session))
    const scale = $derived(store.numeric(CP.ROI_SCALE, camera))
    const x = $derived(store.numeric(CP.ROI_X, camera))
    const area = $derived(roiArea(scale))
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

    // In Wide the window fills most of the area, so Window would show the same as Whole and is not offered.
    const zoomable = $derived(hasWindowView(area))
    const shownMode = $derived<StageMode>(zoomable ? mode : 'whole')

    // The part of the sensor area the stage shows. It follows the window the device has, not one being dragged: a view
    // that moved with the drag would keep the box still under the pointer.
    const viewTarget = $derived(stageView(shownMode, area, { x, y }))

    // The stage glides to a new view. A scale change jumps, since the area's units change with it.
    const viewTween = new Tween(
        untrack(() => viewTarget),
        { duration: VIEW_MS, easing: cubicOut }
    )
    let viewAreaWidth = untrack(() => area.width)

    $effect(() => {
        const next = viewTarget
        const jump = area.width !== viewAreaWidth || reducedMotion()

        viewAreaWidth = area.width
        void viewTween.set(next, jump ? { duration: 0 } : undefined)
    })

    // The view on screen now, and how many CSS pixels one area unit takes on it.
    const view = $derived(viewTween.current)
    const k = $derived(Math.max(stageWidth, 1) / view.w)
    const frameStyle = $derived(windowStyle(view, { x: boxX, y: boxY }))

    // The Sensor tab sits on the window's top edge, unless the view has no room above it: then it hangs inside.
    const tabAbove = $derived(boxY - TAB_H_PX / k >= view.y)
    const tabY = $derived(tabAbove ? boxY - TAB_H_PX / k : boxY)

    $effect(() => {
        const text = tabText
        if (!text) return

        // Its length is in area units, so it is set against the size the letters have there now. The scale would not do:
        // it is ahead of the drawing when the stage has just been measured.
        const measure = () =>
            (tabTextWidth = (text.getComputedTextLength() / parseFloat(text.getAttribute('font-size') ?? '')) * TAB_FONT_PX)

        measure()

        // A font file may come after the popup opened
        document.fonts.addEventListener('loadingdone', measure)

        return () => document.fonts.removeEventListener('loadingdone', measure)
    })

    // The sensor area with the window cut out, so the area is filled and the window shows the picture.
    const areaPath = $derived(
        `M0 0H${area.width}V${area.height}H0Z M${boxX} ${boxY}H${boxX + ROI_SIDE}V${boxY + ROI_SIDE}H${boxX}Z`
    )

    // The window with the crop cut out, dimmed. Drawn in frame pixels, inside the nested svg below that sits on the window
    // and clips to it; that svg starts its own coordinates at the window's corner.
    const dimPath = $derived.by(() => {
        const corners = cropCorners(shownCrop).map(([px, py], index) => `${index === 0 ? 'M' : 'L'}${px} ${py}`)

        return `M0 0H${ROI_SIDE}V${ROI_SIDE}H0Z ${corners.join('')}Z`
    })

    /** What to look for in the two pictures. */
    const checks = $derived(
        camera === FACE_STREAM
            ? [m.config_crop_check_face_whole(), m.config_crop_check_face_level()]
            : [m.config_crop_check_eye_whole(), m.config_crop_check_eye_level(), m.config_crop_check_eye_uncut()]
    )

    // The turn knob's centre, in the crop's own units, above the top edge.
    const turnY = $derived(-shownCrop.height / 2 - STEM_PX / k)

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

    // Draws frames into the window and the model input, and notices when none come while capture runs.
    $effect(() => {
        const ctx = frameCanvas?.getContext('2d')
        const modelCtx = modelCanvas?.getContext('2d')
        if (!ctx || !modelCtx) return

        const image = ctx.createImageData(FRAME_SIDE, FRAME_SIDE)
        const painter = new FramePainter(modelCtx, FRAME_SIDE)
        const reader = new FrameReader(camera)
        let handle = 0
        let lastFrame = performance.now()
        let lastPicture = lastFrame

        // The last picture, so a changed crop repaints the model input even when no new frame comes.
        let lastPixels: Uint8Array | null = null
        let lastCrop = untrack(() => shownCrop)

        const draw = () => {
            handle = requestAnimationFrame(draw)

            const now = performance.now()
            const frame = reader.next()
            const crop = shownCrop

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

                // A changed crop shows at once, also at a low frame rate.
                if (live && lastPixels !== null && crop !== lastCrop) {
                    painter.paint(lastPixels, crop)
                    lastCrop = crop
                }

                return
            }

            grayToRgba(frame.pixels, image.data)
            ctx.putImageData(image, 0, 0)
            painter.paint(frame.pixels, crop)

            lastPixels = frame.pixels
            lastCrop = crop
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

    /** A point in frame pixels, which the crop uses; the frame canvas covers the window exactly. */
    type Point = { x: number; y: number }

    /** What a press took hold of: the crop's body, its turn knob, or one of its handles. */
    type CropPart = { kind: 'body' } | { kind: 'turn' } | { kind: 'side'; sx: -1 | 0 | 1; sy: -1 | 0 | 1 }

    /**
     * The drag in progress. Each one keeps where it started, so every move is computed from the start and cannot drift.
     * The window drag starts from the window's place; a crop drag from the crop as it was when the press came.
     */
    type Gesture =
        | { kind: 'window'; pointerX: number; pointerY: number; x: number; y: number }
        | { kind: 'body' | 'turn'; start: CameraCrop; origin: Point }
        | { kind: 'side'; sx: -1 | 0 | 1; sy: -1 | 0 | 1; start: CameraCrop; origin: Point }

    let gesture: Gesture | null = null

    /** Press the Sensor tab or the window's border: the window moves. */
    function pressWindow(event: PointerEvent) {
        if (busy || opening === null || gesture !== null || overlay === undefined) return

        // The drag takes over from a key move still waiting to go out.
        clearTimeout(keyTimer)

        // The pointer keeps going to the stage, also where it leaves the tab or border
        overlay.setPointerCapture(event.pointerId)
        gesture = { kind: 'window', pointerX: event.clientX, pointerY: event.clientY, x: boxX, y: boxY }
    }

    /** Press the crop: the body moves it, a handle resizes it, the turn knob turns it. */
    function pressCrop(event: PointerEvent, part: CropPart) {
        if (gesture !== null || overlay === undefined || frameCanvas === undefined) return

        // The key move waiting to commit becomes part of this drag
        clearTimeout(cropKeyTimer)

        overlay.setPointerCapture(event.pointerId)
        const origin = toFramePoint(event.clientX, event.clientY, frameCanvas.getBoundingClientRect())

        gesture = { ...part, start: shownCrop, origin }
    }

    function gestureMove(event: PointerEvent) {
        const current = gesture
        if (current === null) return

        if (current.kind === 'window') {
            if (busy) return

            moveBox(current.x + (event.clientX - current.pointerX) / k, current.y + (event.clientY - current.pointerY) / k)

            return
        }

        if (frameCanvas === undefined) return

        const point = toFramePoint(event.clientX, event.clientY, frameCanvas.getBoundingClientRect())

        if (current.kind === 'side') draftCrop = resizedCrop(current.start, current.sx, current.sy, point)
        else if (current.kind === 'turn') draftCrop = turnedCrop(current.start, point, event.shiftKey)
        else draftCrop = movedCrop(current.start, point.x - current.origin.x, point.y - current.origin.y)
    }

    /** The drag ends on release. A window moves on release; a crop is committed then, not on every move. */
    function gestureEnd() {
        const finished = gesture
        if (finished === null) return

        gesture = null

        if (finished.kind === 'window') {
            // A click without a drag changes nothing, and capture keeps running undisturbed.
            if (moving !== null) void applyWindow(scale, moving.x, moving.y)
        } else {
            commitDraft()
        }
    }

    function keydown(event: KeyboardEvent) {
        if (busy || opening === null || gesture !== null) return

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

    /** Commit a crop: the tracking models read it at once, and the settings keep it. */
    function setCrop(next: CameraCrop) {
        clearTimeout(cropKeyTimer)
        draftCrop = null

        void settings.setCameraCrop(camera, clampCrop(next))
    }

    /** Commit the edit in progress, if there is one. */
    function commitDraft() {
        if (draftCrop !== null) setCrop(draftCrop)
    }

    /** Arrow keys move the crop one frame pixel, Shift eight, and the move is committed after a short pause. */
    function cropKeydown(event: KeyboardEvent) {
        if (gesture !== null) return

        const step = event.shiftKey ? 8 : 1
        const moves: Record<string, [number, number]> = {
            ArrowLeft: [-step, 0],
            ArrowRight: [step, 0],
            ArrowUp: [0, -step],
            ArrowDown: [0, step]
        }
        const move = moves[event.key]
        if (!move) return

        event.preventDefault()
        draftCrop = movedCrop(shownCrop, move[0], move[1])

        clearTimeout(cropKeyTimer)
        cropKeyTimer = setTimeout(commitDraft, KEY_SETTLE_MS)
    }

    /** Whether two crops are the same, field by field. */
    function sameCrop(a: CameraCrop, b: CameraCrop): boolean {
        return (
            a.centerX === b.centerX &&
            a.centerY === b.centerY &&
            a.width === b.width &&
            a.height === b.height &&
            a.angleDeg === b.angleDeg
        )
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

        // A crop edit still waiting for its pause goes in with the window
        commitDraft()

        // Arrow keys may have left a move that has not gone out yet.
        if (moving !== null && (await applyWindow(scale, moving.x, moving.y)) !== null) return

        busy = true

        // The window in effect is already this PC's setting for the device; Done only keeps it. These are now what a later
        // Discard goes back to, if stopping capture keeps the popup open.
        opening = currentWindow()
        openingCrop = settings.value.cameraCrops[camera]

        await leave()

        if (!open) onsaved?.()
    }

    /**
     * Restore the values from opening and close; also what closing any other way means. Ignored while another operation
     * runs: closing under a change or a save could not tell what to restore.
     */
    async function discard() {
        if (busy) return

        busy = true

        clearTimeout(keyTimer)
        clearTimeout(cropKeyTimer)
        moving = null
        holdFrames = false
        stale = false
        draftCrop = null

        // The crop goes back whatever the window does: the models read it while the popup is open, and it cannot fail.
        if (!sameCrop(settings.value.cameraCrops[camera], openingCrop)) void settings.setCameraCrop(camera, openingCrop)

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
    extraWide
    bind:open={() => open, next => (next ? (open = true) : void discard())}
    {onclosed}
    title={m.config_roi_title({ camera: title })}
>
    <div class="form">
        <div class="columns">
            <div class="stage-column">
                <div class="stage" data-palette={picturePalette} bind:clientWidth={stageWidth} {@attach tourTarget('cropStage')}>
                    <!-- The live picture: the raw frame the device sends, drawn at the window's place -->
                    <div
                        class="frame"
                        class:stale
                        style:left="{frameStyle.left}%"
                        style:top="{frameStyle.top}%"
                        style:width="{frameStyle.width}%"
                        style:height="{frameStyle.height}%"
                    >
                        <canvas bind:this={frameCanvas} width={FRAME_SIDE} height={FRAME_SIDE} class:hidden={!live}></canvas>
                    </div>

                    <!-- The pointer goes to the sensor area, the window's border and tab, and the crop; the keyboard goes to the focusable parts -->
                    <svg
                        bind:this={overlay}
                        class="overlay"
                        role="presentation"
                        viewBox="{view.x} {view.y} {view.w} {view.h}"
                        onpointermove={gestureMove}
                        onpointerup={gestureEnd}
                        onpointercancel={gestureEnd}
                    >
                        <defs>
                            <pattern id="crop-grid-{uid}" class="grid" width="32" height="32" patternUnits="userSpaceOnUse">
                                <path d="M32 0H0V32" fill="none" vector-effect="non-scaling-stroke" />
                            </pattern>
                        </defs>

                        <!-- The sensor area outside the window, filled, with a faint grid over it -->
                        <path class="area" d={areaPath} fill-rule="evenodd" />
                        <path class="grid-fill" d={areaPath} fill-rule="evenodd" fill="url(#crop-grid-{uid})" />

                        <!-- The window's outside around the crop, dimmed; clipped to the window so nothing spills -->
                        <svg x={boxX} y={boxY} width={ROI_SIDE} height={ROI_SIDE} overflow="hidden">
                            <path class="dim" d={dimPath} fill-rule="evenodd" />
                        </svg>

                        <!-- The window's border, and an invisible band around it that takes the drag -->
                        <rect class="window-border" x={boxX} y={boxY} width={ROI_SIDE} height={ROI_SIDE} />
                        <rect
                            class="window-grab"
                            x={boxX}
                            y={boxY}
                            width={ROI_SIDE}
                            height={ROI_SIDE}
                            style:stroke-width={BORDER_GRAB_PX / k}
                            role="presentation"
                            onpointerdown={pressWindow}
                        />

                        <g
                            transform="translate({boxX + shownCrop.centerX} {boxY +
                                shownCrop.centerY}) rotate({shownCrop.angleDeg})"
                        >
                            <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
                            <rect
                                class="body"
                                x={-shownCrop.width / 2}
                                y={-shownCrop.height / 2}
                                width={shownCrop.width}
                                height={shownCrop.height}
                                tabindex="0"
                                role="application"
                                aria-label={m.config_crop_box()}
                                onpointerdown={event => pressCrop(event, { kind: 'body' })}
                                onkeydown={cropKeydown}
                            />

                            <line class="stem" x1="0" y1={-shownCrop.height / 2} x2="0" y2={turnY} />

                            {#each HANDLES as handle (`${handle.sx},${handle.sy}`)}
                                <circle
                                    class="handle"
                                    cx={(handle.sx * shownCrop.width) / 2}
                                    cy={(handle.sy * shownCrop.height) / 2}
                                    r={HANDLE_PX / k}
                                    role="presentation"
                                    style:cursor={handle.cursor}
                                    onpointerdown={event => pressCrop(event, { kind: 'side', sx: handle.sx, sy: handle.sy })}
                                />
                            {/each}

                            <circle
                                class="turn"
                                cx="0"
                                cy={turnY}
                                r={TURN_PX / k}
                                role="presentation"
                                onpointerdown={event => pressCrop(event, { kind: 'turn' })}
                            />
                        </g>

                        <!-- Last, so the tab stays grabbable where the crop reaches past the window's top -->
                        <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
                        <g
                            class="tab"
                            tabindex="0"
                            role="application"
                            aria-label={m.config_roi_box()}
                            onpointerdown={pressWindow}
                            onkeydown={keydown}
                        >
                            <rect
                                x={boxX}
                                y={tabY}
                                width={(tabTextWidth + 2 * TAB_PAD_PX) / k}
                                height={TAB_H_PX / k}
                                rx={4 / k}
                            />
                            <text
                                bind:this={tabText}
                                x={boxX + TAB_PAD_PX / k}
                                y={tabY + TAB_H_PX / k / 2}
                                dominant-baseline="central"
                                font-size={TAB_FONT_PX / k}
                            >
                                {m.config_crop_sensor_tab()}
                            </text>
                        </g>
                    </svg>

                    <!-- Sits above the overlay so it can be pressed while the crop covers the window -->
                    <div
                        class="window-layer"
                        style:left="{frameStyle.left}%"
                        style:top="{frameStyle.top}%"
                        style:width="{frameStyle.width}%"
                        style:height="{frameStyle.height}%"
                    >
                        {#if !live}
                            <button type="button" class="preview" disabled={busy || capture !== 'stopped'} onclick={preview}>
                                {m.config_roi_preview()}
                            </button>
                        {/if}
                    </div>
                </div>

                <div class="tools" {@attach tourTarget('cropTools')}>
                    <div class="controls">
                        <Segmented
                            bind:value={() => String(scale), next => void changeScale(Number(next))}
                            disabled={busy || opening === null || (capture !== 'stopped' && capture !== 'running')}
                            aria-label={m.config_roi_scale()}
                            options={[
                                { value: '0', label: m.config_roi_scale_wide() },
                                { value: '1', label: m.config_roi_scale_zoom() }
                            ]}
                        />

                        <ConfirmButton
                            size="md"
                            label={m.config_crop_reset_window()}
                            question={m.config_crop_reset_window_confirm()}
                            action={m.common_reset()}
                            disabled={busy || opening === null}
                            onConfirm={reset}
                        />

                        <div class="view-switch">
                            <Segmented
                                bind:value={() => shownMode, next => (mode = next as StageMode)}
                                disabled={!zoomable}
                                aria-label={m.config_crop_view()}
                                options={[
                                    { value: 'whole', label: m.config_crop_view_whole() },
                                    { value: 'window', label: m.config_crop_view_window() }
                                ]}
                            />
                        </div>
                    </div>

                    {#if turboCamera}
                        <p class="hint">{m.config_roi_turbo_note()}</p>
                    {/if}

                    {#if skipRows}
                        <p class="hint">{m.config_roi_skip_rows_note()}</p>
                    {/if}

                    <!-- What each part of the box does, in the colours it has in the picture -->
                    <ul class="key">
                        <li><Move size="1.1em" aria-hidden="true" /><span><Emphasis text={m.config_crop_key_move()} /></span></li>
                        <li>
                            <RotateCw size="1.1em" aria-hidden="true" /><span><Emphasis text={m.config_crop_key_turn()} /></span>
                        </li>
                        <li>
                            <Scaling size="1.1em" aria-hidden="true" /><span><Emphasis text={m.config_crop_key_size()} /></span>
                        </li>
                        <li>
                            <span class="window-sign" data-palette={picturePalette} aria-hidden="true"></span>
                            <span><Emphasis text={m.config_crop_key_window()} /></span>
                        </li>
                    </ul>
                </div>
            </div>

            <div class="side-column">
                <div class="compare" {@attach tourTarget('cropModel')}>
                    <div class="pictures" {@attach tourTarget('cropPictures')}>
                        <figure>
                            <figcaption><Image size="1.1em" aria-hidden="true" />{m.config_crop_example()}</figcaption>

                            <CropExample {camera} />
                        </figure>

                        <figure>
                            <figcaption><Camera size="1.1em" aria-hidden="true" />{m.config_crop_live()}</figcaption>

                            <div class="model" data-palette={picturePalette}>
                                <canvas
                                    bind:this={modelCanvas}
                                    width={FRAME_SIDE}
                                    height={FRAME_SIDE}
                                    class:hidden={!live}
                                    aria-label={m.config_crop_model_input()}
                                ></canvas>

                                <!-- What the model found in it, so a crop that cuts the eye shows at once -->
                                <LandmarkOverlay {camera} visible={live && settings.value.showLandmarks} />
                            </div>
                        </figure>
                    </div>

                    <ul class="checks">
                        {#each checks as check (check)}
                            <li>{check}</li>
                        {/each}
                    </ul>
                </div>

                <!-- Here too, since nothing shows in the pictures before the LED is on. Like the flips, it acts at once and
                     Discard leaves it. -->
                <div {@attach tourTarget('cropLed')}>
                    <LedRow {camera} />
                </div>

                <Separator />

                <Collapsible>
                    {#snippet title()}{m.config_crop_details()}{/snippet}
                    {#snippet aside()}<span class="hint">{m.config_crop_details_note()}</span>{/snippet}

                    <div class="details">
                        <div class="fields">
                            <CropField
                                label={m.config_crop_center_x()}
                                value={shownCrop.centerX}
                                min={0}
                                max={FRAME_SIDE}
                                onCommit={centerX => setCrop({ ...shownCrop, centerX })}
                            />
                            <CropField
                                label={m.config_crop_center_y()}
                                value={shownCrop.centerY}
                                min={0}
                                max={FRAME_SIDE}
                                onCommit={centerY => setCrop({ ...shownCrop, centerY })}
                            />
                            <CropField
                                label={m.config_crop_width()}
                                value={shownCrop.width}
                                min={CROP_SIDE_RANGE.min}
                                max={CROP_SIDE_RANGE.max}
                                onCommit={width => setCrop({ ...shownCrop, width })}
                            />
                            <CropField
                                label={m.config_crop_height()}
                                value={shownCrop.height}
                                min={CROP_SIDE_RANGE.min}
                                max={CROP_SIDE_RANGE.max}
                                onCommit={height => setCrop({ ...shownCrop, height })}
                            />
                            <CropField
                                label={m.config_crop_angle()}
                                value={shownCrop.angleDeg}
                                min={-180}
                                max={180}
                                onCommit={angleDeg => setCrop({ ...shownCrop, angleDeg })}
                            />
                            <ConfirmButton
                                size="md"
                                label={m.config_crop_reset()}
                                question={m.config_crop_reset_confirm()}
                                action={m.common_reset()}
                                onConfirm={() => setCrop(DEFAULT_CROPS[camera])}
                            />
                        </div>

                        <div class="flips">
                            <p class="hint">{m.config_crop_flip_hint()}</p>
                            <FlipButtons {camera} disabled={capture === null} />
                        </div>
                    </div>
                </Collapsible>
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
    </div>

    {#snippet actions()}
        <Button variant="secondary" disabled={busy} onclick={discard}>{m.config_roi_discard()}</Button>
        <Button variant="primary" disabled={busy || opening === null} onclick={save} {@attach tourTarget('cropSave')}>
            {m.config_roi_save()}
        </Button>
    {/snippet}
</Dialog>

<style>
    /* minmax(0, ...) throughout: the stage's width decides the zoom, so its content must not be able to widen it */
    .form {
        display: grid;
        gap: var(--s-4);
        min-width: 0;
        color: var(--ink);
    }

    /*
     * The stage takes the room the window has, both ways: across, what is left beside the side column (the dialog's margins
     * and padding, 2 x 24 px each, the 24 px gap, the column with at least 300 px, and some for a scrollbar), up to the
     * dialog's 92rem; and down, what is left under the title, the controls, the key, the buttons and the tutorial's row of
     * icons. The dialog fits around it, so a wide window leaves no gap between the columns. No percentage here: the dialog
     * sizes itself from this width, and a percentage of it would leave the column its content's width, too narrow for the
     * side column to fit.
     */
    .columns {
        --stage: max(500px, min(calc(100vw - 440px), calc(92rem - 512px), calc((100vh - var(--tour-room) - 340px) * 4 / 3)));

        display: flex;
        align-items: flex-start;
        gap: var(--s-6);
    }

    .stage-column {
        flex: 0 0 auto;
        width: var(--stage);
        display: grid;
        gap: var(--s-3);
        align-content: start;
        min-width: 0;
    }

    /*
     * As wide as the stage leaves it, so the two pictures are as large as they can be. In a low window they give way, since
     * the tutorial's words go under them.
     */
    .side-column {
        flex: 0 0 clamp(300px, min(calc(100vw - var(--stage) - 140px), calc((100vh - var(--tour-room)) * 0.68)), 420px);
        display: grid;
        gap: var(--s-3);
        align-content: start;
        min-width: 0;
    }

    .tools {
        display: grid;
        gap: var(--s-3);
        min-width: 0;
    }

    .hint {
        margin: 0;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        margin: 0;
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    /* The stage shows the sensor area at 4:3; its width follows the column, and the height of the window */
    .stage {
        position: relative;
        width: 100%;
        aspect-ratio: 4 / 3;
        overflow: hidden;
        border-radius: var(--r-control);
        background: var(--void);
    }

    .frame {
        position: absolute;
        background: var(--void);

        &.stale::after {
            content: '';
            position: absolute;
            inset: 0;
            background: repeating-linear-gradient(45deg, rgb(0 0 0 / 0.6) 0 0.5rem, rgb(0 0 0 / 0.35) 0.5rem 1rem);
            pointer-events: none;
        }
    }

    .window-layer {
        position: absolute;
        display: grid;
        place-items: center;
        pointer-events: none;
    }

    .overlay {
        position: absolute;
        inset: 0;
        width: 100%;
        height: 100%;
        overflow: hidden;
        touch-action: none;
        user-select: none;
    }

    .area {
        fill: var(--twilight);
        pointer-events: none;
    }

    .grid path {
        stroke: var(--twilight-hi);
    }

    .grid-fill {
        pointer-events: none;
    }

    .dim {
        fill: rgb(18 17 27 / 0.55);
        pointer-events: none;
    }

    .window-border {
        fill: none;
        stroke: var(--star);
        stroke-width: 2px;
        vector-effect: non-scaling-stroke;
        pointer-events: none;
    }

    /* Transparent but still hit-tested: pointer-events stroke takes the press, not the paint */
    .window-grab {
        fill: none;
        stroke: transparent;
        pointer-events: stroke;
        cursor: move;
    }

    .tab {
        cursor: move;
        outline: none;

        & rect {
            fill: var(--star);
        }

        & text {
            fill: var(--star-ink);
            font-family: var(--font-body);
            font-weight: 600;
            pointer-events: none;
        }

        &:focus-visible rect {
            fill: var(--moon);
        }
    }

    .body {
        fill: transparent;
        stroke: var(--moon);
        stroke-width: 1.5px;
        vector-effect: non-scaling-stroke;
        pointer-events: all;
        cursor: move;

        /* The browser's focus ring would follow the turned box's bounds and spill past the window; a thicker stroke shows keyboard focus instead */
        outline: none;

        &:focus-visible {
            stroke-width: 3px;
        }
    }

    .stem {
        stroke: var(--moon);
        stroke-width: 1.5px;
        vector-effect: non-scaling-stroke;
        pointer-events: none;
    }

    .handle {
        fill: var(--moon);
        stroke: var(--void);
        stroke-width: 1.5px;
        vector-effect: non-scaling-stroke;
    }

    .turn {
        fill: var(--dusk);
        stroke: var(--moon);
        stroke-width: 2px;
        vector-effect: non-scaling-stroke;
        cursor: grab;
    }

    .controls {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-3);
    }

    .view-switch {
        margin-left: auto;
    }

    .preview {
        width: fit-content;
        height: fit-content;
        padding: var(--s-2) var(--s-3);
        border: 0;
        border-radius: var(--r-control);
        background: var(--twilight);
        color: var(--ink);
        font-size: var(--fs-sm);
        pointer-events: auto;

        &:disabled {
            color: var(--ink-faint);
        }
    }

    .key,
    .checks {
        display: grid;
        margin: 0;
        padding: 0;
        color: var(--ink);
        font-size: var(--fs-sm);
        list-style: none;
    }

    .key {
        grid-template-columns: repeat(2, minmax(0, 1fr));
        gap: var(--s-2) var(--s-4);
    }

    .key li,
    .checks li,
    figcaption {
        display: flex;
        align-items: center;
        gap: var(--s-2);
    }

    .key li :global(svg),
    figcaption :global(svg) {
        flex: none;
    }

    /* A piece of the window's border, in the colour it has in the picture */
    .window-sign {
        flex: none;
        width: 1.1em;
        height: 1.1em;
        border: 2px solid var(--star);
        border-radius: 2px;
    }

    .compare,
    .pictures {
        display: grid;
        gap: var(--s-3);
    }

    .pictures {
        grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    figure {
        display: grid;
        gap: var(--s-2);
        margin: 0;
        min-width: 0;
    }

    figcaption {
        font-weight: 600;
    }

    .checks {
        gap: var(--s-1);

        /* Rings, not check marks: these are what to look for, and nothing here knows whether it is so */
        & li::before {
            content: '';
            flex: none;
            width: 0.5em;
            height: 0.5em;
            border: 1.5px solid var(--ink-dim);
            border-radius: 50%;
        }
    }

    .model {
        position: relative;
        aspect-ratio: 1;
        overflow: hidden;
        border-radius: var(--r-control);
        background: var(--void);
    }

    .details {
        display: grid;
        gap: var(--s-4);
    }

    .flips {
        display: flex;
        align-items: center;
        gap: var(--s-2);

        & .hint {
            flex: 1;
        }
    }

    .fields {
        display: grid;
        grid-template-columns: repeat(3, minmax(0, 1fr));
        align-items: end;
        gap: var(--s-2);
    }

    canvas {
        display: block;
        width: 100%;
        height: 100%;

        &.hidden {
            visibility: hidden;
        }
    }
</style>
