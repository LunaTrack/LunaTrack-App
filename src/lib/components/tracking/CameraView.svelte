<script lang="ts">
    import CameraOff from '@lucide/svelte/icons/camera-off'
    import { untrack } from 'svelte'
    import { fade } from 'svelte/transition'
    import { FRAME_SIDE } from '$lib/api/frames'
    import { motionMs, QUICK_MS } from '$lib/motion'
    import { paletteOf } from '$lib/palettes'
    import { m } from '$lib/paraglide/messages'
    import { FramePainter } from '$lib/render'
    import { client } from '$lib/state/client.svelte'
    import { FrameReader, viewHold } from '$lib/state/frames.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import LandmarkOverlay from './LandmarkOverlay.svelte'

    interface Props {
        stream: number
        label: string
        /** Keep the picture on screen and take no more frames. A view without one yet takes the next. */
        frozen?: boolean
    }

    let { stream, label, frozen = false }: Props = $props()

    /** Without a new frame for this long the picture counts as gone, so a stopped capture shows the placeholder. */
    const STALE_MS = 1000

    let canvas: HTMLCanvasElement | undefined = $state()

    // Updated only when it changes, never per frame.
    let live = $state(false)

    const paused = $derived(viewHold.held)
    // The backend's figure: the pictures that reach the page are thinned to 30 a second, whatever the camera runs at.
    const fps = $derived(Math.round(client.stats?.streams[stream]?.decodeFps ?? 0))

    $effect(() => {
        const ctx = canvas?.getContext('2d')
        if (!ctx) return

        // One painter reused for every frame.
        const painter = new FramePainter(ctx, FRAME_SIDE)
        const reader = new FrameReader(stream)
        let handle = 0
        let lastDraw = 0
        let lastPixels: Uint8Array | null = null

        // Untracked: a changed crop is the draw loop's business, and rerunning this effect would lose the picture.
        let lastCrop = untrack(() => settings.value.cameraCrops[stream])

        const draw = () => {
            handle = requestAnimationFrame(draw)

            if (frozen && live) return

            // Skip the work unless a new frame arrived since the last tick.
            const frame = reader.next()
            const crop = settings.value.cameraCrops[stream]

            if (frame === null) {
                if (live && performance.now() - lastDraw > STALE_MS) {
                    live = false
                } else if (live && lastPixels !== null && crop !== lastCrop) {
                    // A changed crop shows at once, also at a low frame rate.
                    painter.paint(lastPixels, crop)
                    lastCrop = crop
                }

                return
            }

            // Held: the dialog above is what is being watched.
            if (viewHold.held) {
                if (live) live = false

                return
            }

            painter.paint(frame.pixels, crop)

            lastPixels = frame.pixels
            lastCrop = crop
            lastDraw = performance.now()
            live = true
        }
        handle = requestAnimationFrame(draw)

        return () => cancelAnimationFrame(handle)
    })
</script>

<!-- What is drawn over the picture is made for a dark one, so a light palette gives way to a dark one here -->
<div class="view" data-palette={paletteOf(settings.value.palette).picture} {@attach tourTarget(`picture${stream}`)}>
    <canvas bind:this={canvas} width={FRAME_SIDE} height={FRAME_SIDE} aria-label={label} class:hidden={!live}></canvas>

    <!-- The canvas shows the crop the model reads, so the points land on it as they are -->
    <!-- No points over a frozen picture, which they would move on from -->
    <LandmarkOverlay camera={stream} visible={live && !frozen && settings.value.showLandmarks} />

    {#if live}
        <span class="fps num" transition:fade={{ duration: motionMs(QUICK_MS) }}>{m.status_fps({ fps })}</span>
    {:else}
        <div class="none" transition:fade={{ duration: motionMs(QUICK_MS) }}>
            <CameraOff size="2rem" aria-hidden="true" />
            {paused ? m.tracking_view_paused() : m.tracking_no_picture()}
        </div>
    {/if}
</div>

<style>
    .view {
        position: relative;
        width: 100%;
        aspect-ratio: 1;
        overflow: hidden;
        border-radius: var(--r-control);
        background: var(--void);
    }

    canvas {
        display: block;
        width: 100%;
        height: 100%;
        image-rendering: auto;
        transition:
            opacity var(--t-mid) var(--ease),
            visibility var(--t-mid);

        &.hidden {
            visibility: hidden;
            opacity: 0;
        }
    }

    .fps {
        position: absolute;
        top: var(--s-2);
        left: var(--s-2);
        padding: 2px var(--s-3);
        border-radius: var(--r-pill);
        background: color-mix(in oklab, var(--void) 75%, transparent);
        color: var(--ink-dim);
        font-size: var(--fs-xs);
    }

    .none {
        position: absolute;
        inset: 0;
        display: grid;
        place-content: center;
        justify-items: center;
        gap: var(--s-2);
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }
</style>
