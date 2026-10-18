<script lang="ts">
    import { FRAME_SIDE } from '$lib/api/frames'
    import { grayToRgba } from '$lib/render'
    import { frameRates, takeFrame } from '$lib/state/frames.svelte'

    let { stream }: { stream: number } = $props()

    let canvas: HTMLCanvasElement | undefined = $state()

    // Shown beside the canvas; updated only when a frame is actually drawn.
    let epoch = $state<number | null>(null)
    let frameIndex = $state<string | null>(null)

    const fps = $derived(frameRates.fps[stream] ?? 0)

    $effect(() => {
        const ctx = canvas?.getContext('2d')
        if (!ctx) return

        // One ImageData reused for every frame.
        const image = ctx.createImageData(FRAME_SIDE, FRAME_SIDE)
        let handle = 0

        const draw = () => {
            handle = requestAnimationFrame(draw)

            // Skip the work unless a new frame arrived since the last tick.
            const frame = takeFrame(stream)
            if (frame === null) return

            grayToRgba(frame.pixels, image.data)
            ctx.putImageData(image, 0, 0)
            epoch = frame.epoch
            frameIndex = frame.frameIndex.toString()
        }
        handle = requestAnimationFrame(draw)

        return () => cancelAnimationFrame(handle)
    })
</script>

<figure>
    <canvas bind:this={canvas} width={FRAME_SIDE} height={FRAME_SIDE} aria-label="Camera {stream}"></canvas>
    <figcaption>
        Stream {stream}: epoch {epoch ?? '-'}, frame {frameIndex ?? '-'}, {fps.toFixed(1)} fps (UI)
    </figcaption>
</figure>

<style>
    canvas {
        width: 448px;
        height: 448px;
        image-rendering: pixelated;
        background: #000;
    }
</style>
