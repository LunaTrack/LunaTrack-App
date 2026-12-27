<script lang="ts" module>
    import type { Gesture } from '$lib/tutorial/bubbles'
    import type { Point, Rect } from '$lib/tutorial/spotlight'

    /** What the pointer shows, in window pixels: a press at a place, or a way from it, with a box it takes along or not. */
    export interface Demo {
        kind: 'press' | 'slide' | 'drag'
        at: Point
        way: Point
        /** Side of the box that is dragged. */
        box: number
    }

    /** How much of a slider's track the pointer moves along. */
    const SLIDE = 0.4

    /** Side of the box that is dragged, and how far it goes, as parts of the height of what it is dragged over. */
    const BOX = 0.45
    const DRAG: Point = { x: 0.4, y: 0.12 }

    /**
     * Find what the pointer has to show on a target.
     *
     * @param gesture What the user does with it.
     * @param target The target.
     * @param visiblePart The part of an element that is in view.
     * @returns The example, or null for a gesture that needs none, or a target that has no such control.
     */
    export function demoFor(gesture: Gesture, target: Element, visiblePart: (element: Element) => Rect | null): Demo | null {
        if (gesture === 'press') {
            // The target may be the row a button or a switch is in
            const control = target.matches('button, a') ? target : target.querySelector('[role="switch"], button, a')
            const part = visiblePart(control ?? target)

            return part && { kind: 'press', at: middle(part), way: { x: 0, y: 0 }, box: 0 }
        }

        if (gesture === 'adjust') {
            const thumb = target.querySelector('[role="slider"]')
            const part = thumb && visiblePart(thumb)
            const track = thumb?.parentElement?.getBoundingClientRect()

            return part && track
                ? { kind: 'slide', at: middle(part), way: { x: Math.round(track.width * SLIDE), y: 0 }, box: 0 }
                : null
        }

        const part = gesture === 'drag' ? visiblePart(target) : null
        if (!part) return null

        const height = part.bottom - part.top
        const way = { x: Math.round(height * DRAG.x), y: Math.round(height * DRAG.y) }
        const { x, y } = middle(part)

        // Half of the way lies on each side of the middle
        return {
            kind: 'drag',
            at: { x: x - Math.round(way.x / 2), y: y - Math.round(way.y / 2) },
            way,
            box: Math.round(height * BOX)
        }
    }

    function middle({ left, top, right, bottom }: Rect): Point {
        return { x: Math.round((left + right) / 2), y: Math.round((top + bottom) / 2) }
    }
</script>

<script lang="ts">
    interface Props {
        demo: Demo
    }

    let { demo }: Props = $props()
</script>

<!-- A pointer that does what the instruction says, over and over. It takes no presses itself. -->
<div
    class="demo {demo.kind}"
    style:left="{demo.at.x}px"
    style:top="{demo.at.y}px"
    style:--way-x="{demo.way.x}px"
    style:--way-y="{demo.way.y}px"
    aria-hidden="true"
>
    {#if demo.kind === 'press'}
        <span class="ripple"></span>
    {/if}

    <div class="moving">
        {#if demo.kind === 'drag'}
            <span class="box" style:width="{demo.box}px"></span>
        {/if}

        <!-- Drawn from its tip, which is at the place itself -->
        <svg viewBox="0 0 24 24">
            <path d="M5 3L19.5 11.2L13 13L9.8 19.2Z" />
        </svg>
    </div>
</div>

<style>
    /* With the highlight (54), and after it in the page, so it is over the veil and the arrow */
    .demo {
        position: fixed;
        z-index: 54;
        width: 0;
        height: 0;
        pointer-events: none;
    }

    .moving {
        position: absolute;
        transform-origin: 0 0;
        will-change: transform, opacity;
    }

    .press .moving {
        animation: press 2.2s ease-in-out infinite;
    }

    .slide .moving {
        animation: move 2.6s ease-in-out infinite;
    }

    .drag .moving {
        animation: move 2.8s ease-in-out infinite;
    }

    /* The tip of the arrow is at 5, 3 of 24 */
    svg {
        position: absolute;
        left: calc(-40px * 5 / 24);
        top: calc(-40px * 3 / 24);
        width: 40px;
        height: 40px;
        overflow: visible;
        filter: drop-shadow(0 3px 5px var(--tour-dark));
    }

    path {
        fill: var(--tour-ink);
        stroke: var(--tour-dark);
        stroke-width: 1.3;
        stroke-linejoin: round;
    }

    .ripple {
        position: absolute;
        width: 58px;
        height: 58px;
        margin: -29px;
        border: 3px solid var(--star);
        border-radius: 50%;
        animation: ripple 2.2s ease-out infinite;
    }

    .box {
        position: absolute;
        aspect-ratio: 1;
        border: 3px dashed var(--star);
        translate: -50% -50%;
    }

    @keyframes press {
        0% {
            transform: translate(52px, 45px);
            opacity: 0;
        }

        35% {
            transform: none;
            opacity: 1;
        }

        45% {
            transform: scale(0.82);
        }

        56% {
            transform: none;
        }

        88% {
            opacity: 1;
        }

        100% {
            opacity: 0;
        }
    }

    @keyframes ripple {
        0%,
        44% {
            transform: scale(0.3);
            opacity: 0;
        }

        48% {
            opacity: 1;
        }

        85%,
        100% {
            transform: scale(1.25);
            opacity: 0;
        }
    }

    @keyframes move {
        0% {
            opacity: 0;
        }

        15% {
            transform: none;
            opacity: 1;
        }

        70%,
        88% {
            transform: translate(var(--way-x), var(--way-y));
            opacity: 1;
        }

        100% {
            transform: translate(var(--way-x), var(--way-y));
            opacity: 0;
        }
    }
</style>
