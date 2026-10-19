<script lang="ts">
    import CameraOff from '@lucide/svelte/icons/camera-off'
    import { FRAME_SIDE } from '$lib/api/frames'
    import { m } from '$lib/paraglide/messages'
    import { grayToRgba } from '$lib/render'
    import { frameRates, takeFrame } from '$lib/state/frames.svelte'

    let { stream, label }: { stream: number; label: string } = $props()

    /** Without a new frame for this long the picture counts as gone, so a stopped capture shows the placeholder. */
    const STALE_MS = 1000

    let canvas: HTMLCanvasElement | undefined = $state()

    // Updated only when it changes, never per frame.
    let live = $state(false)

    const fps = $derived(Math.round(frameRates.fps[stream] ?? 0))

    $effect(() => {
        const ctx = canvas?.getContext('2d')
        if (!ctx) return

        // One ImageData reused for every frame.
        const image = ctx.createImageData(FRAME_SIDE, FRAME_SIDE)
        let handle = 0
        let lastDraw = 0

        const draw = () => {
            handle = requestAnimationFrame(draw)

            // Skip the work unless a new frame arrived since the last tick.
            const frame = takeFrame(stream)
            if (frame === null) {
                if (live && performance.now() - lastDraw > STALE_MS) live = false

                return
            }

            grayToRgba(frame.pixels, image.data)
            ctx.putImageData(image, 0, 0)

            lastDraw = performance.now()
            live = true
        }
        handle = requestAnimationFrame(draw)

        return () => cancelAnimationFrame(handle)
    })
</script>

<div class="view">
    <canvas bind:this={canvas} width={FRAME_SIDE} height={FRAME_SIDE} aria-label={label} class:hidden={!live}></canvas>

    {#if live}
        <span class="fps num">{m.status_fps({ fps })}</span>
    {:else}
        <div class="none">
            <CameraOff size="2rem" aria-hidden="true" />
            {m.tracking_no_picture()}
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

        &.hidden {
            visibility: hidden;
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
