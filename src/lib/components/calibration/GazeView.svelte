<script lang="ts">
    import { onMount } from 'svelte'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'

    interface Props {
        /** Side id whose gaze is drawn; reads the x and y axes of the watched item. */
        side: string
        /** Name of the side, shown under the square. */
        label: string
    }

    let { side, label }: Props = $props()

    /** Share of the square kept free around the unit range, so a dot at the edge stays whole. */
    const PADDING = 0.08

    /** Dot radius in CSS pixels. */
    const DOT = 5

    let canvas: HTMLCanvasElement

    onMount(() => {
        const context = canvas.getContext('2d')
        if (!context) return

        // Colours come from the tokens; read again on resize, which also happens when the text size changes.
        let colors = { raw: '', calib: '', faint: '' }
        let size = 0
        let ratio = 1
        let frame = 0

        const readColors = () => {
            const style = getComputedStyle(canvas)

            colors = {
                raw: style.getPropertyValue('--raw').trim(),
                calib: style.getPropertyValue('--calib').trim(),
                faint: style.getPropertyValue('--ink-faint').trim()
            }
        }

        const resize = () => {
            ratio = window.devicePixelRatio || 1
            size = canvas.clientWidth
            canvas.width = Math.round(size * ratio)
            canvas.height = Math.round(size * ratio)
            readColors()
        }

        /** Map a value in [-1, 1] to a pixel; y points up. */
        const toPixel = (x: number, y: number): [number, number] => {
            const half = size / 2
            const reach = half * (1 - PADDING)
            const cx = half + Math.max(-1, Math.min(1, x)) * reach
            const cy = half - Math.max(-1, Math.min(1, y)) * reach

            // Dots stay fully inside the canvas even when the value is out of range.
            return [Math.min(size - DOT, Math.max(DOT, cx)), Math.min(size - DOT, Math.max(DOT, cy))]
        }

        const dot = (x: number, y: number, color: string) => {
            const [px, py] = toPixel(x, y)

            context.fillStyle = color
            context.beginPath()
            context.arc(px, py, DOT, 0, Math.PI * 2)
            context.fill()
        }

        const draw = () => {
            frame = requestAnimationFrame(draw)

            context.setTransform(ratio, 0, 0, ratio, 0, 0)
            context.clearRect(0, 0, size, size)

            const half = size / 2
            const reach = half * (1 - PADDING)

            // Crosshair and the unit circle: faint orientation, not data
            context.strokeStyle = colors.faint
            context.globalAlpha = 0.35
            context.lineWidth = 1
            context.beginPath()
            context.moveTo(half, half - reach)
            context.lineTo(half, half + reach)
            context.moveTo(half - reach, half)
            context.lineTo(half + reach, half)
            context.stroke()
            context.beginPath()
            context.arc(half, half, reach, 0, Math.PI * 2)
            context.stroke()
            context.globalAlpha = 1

            // Not reactive on purpose: this loop runs on its own frame and reads the newest snapshot
            const snapshot = calibration.latest()
            const axes = snapshot?.sides.find(s => s.side === side)?.axes
            const x = axes?.find(a => a.axis === 'x')
            const y = axes?.find(a => a.axis === 'y')
            if (!x || !y) return

            dot(x.centered, y.centered, colors.raw)
            dot(x.final, y.final, colors.calib)
        }

        const observer = new ResizeObserver(resize)
        observer.observe(canvas)
        resize()
        frame = requestAnimationFrame(draw)

        return () => {
            cancelAnimationFrame(frame)
            observer.disconnect()
        }
    })
</script>

<figure>
    <canvas bind:this={canvas} aria-label={m.calib_gaze_view({ side: label })}></canvas>

    <figcaption>{label}</figcaption>
</figure>

<style>
    figure {
        display: grid;
        gap: var(--s-1);
        margin: 0;
    }

    canvas {
        display: block;
        width: 100%;
        aspect-ratio: 1;
        border-radius: var(--r-control);
        background: var(--void);
    }

    figcaption {
        color: var(--ink-dim);
        font-size: var(--fs-xs);
        text-align: center;
    }
</style>
