<script lang="ts">
    import { untrack } from 'svelte'
    import { reducedMotion } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import type { Gesture, TourTarget } from '$lib/tutorial/bubbles'
    import {
        arrowBetween,
        dimPath,
        grow,
        intersection,
        LIT_RADIUS,
        mergeRects,
        placeOnDark,
        roomAround,
        type Arrow,
        type Rect,
        type Size
    } from '$lib/tutorial/spotlight'
    import { tourTargets } from '$lib/tutorial/targets'
    import { Button } from '$lib/ui'
    import Emphasis from './Emphasis.svelte'
    import PointerDemo, { demoFor, type Demo } from './PointerDemo.svelte'

    interface Props {
        /** A page change is being drawn, and nothing is where it will be yet. */
        turning: boolean
    }

    let { turning }: Props = $props()

    /** How far the light reaches past what is lit, in px. */
    const LIT_GAP = 4

    /** Room between the target and the line around it, in px. More than the light, so the line is always on the dark. */
    const RING_GAP = 8

    /** Room between that line and the edge of the window, in px. A target that reaches the edge is lit a little less far. */
    const EDGE_GAP = 4

    /** Least part of the target, in each direction, that must be in view to point at it. */
    const LEAST_VISIBLE = 0.4

    /** The widths the words may have, in rem. The narrow ones are for a window that is mostly taken, as by the crop popup. */
    const WIDTHS = [48, 36, 28]

    /** Width beside a dialog that is free to use as a whole, in rem. */
    const BESIDE = 15

    /**
     * The layers that blur the page behind the words, in px, from the one that reaches furthest to the one right behind them.
     * Each also blurs what those before it did, so the blur grows towards the words and ends nowhere in a line.
     */
    const BLURS = [2.5, 5, 10, 20]

    /** How far the first of them reaches past the words, in px. */
    const BLUR_REACH = 80

    /** How long the page stays dark without anything to point at, as while a page or a dialog opens, in ms. */
    const HOLD_MS = 250

    /** Reaches past any window. */
    const FAR = 1e5

    /** What is drawn, in window pixels. */
    interface Drawing {
        veil: string
        ring: Rect
        words: Rect
        /** How far the blur behind the words reaches on each side. */
        soft: Rect
        /** The words found no place that is all dark. */
        onLit: boolean
        arrow: Arrow | null
        demo: Demo | null
    }

    let words: HTMLElement | undefined = $state()

    // Null while the target cannot be seen
    let drawing = $state.raw<Drawing | null>(null)

    // The veil goes on from one thing to the next, and under the screens in between, so that the page never flashes up
    let dark = $state(false)
    let veil = $state('')

    // How large the words are at each width
    let sizes: readonly Size[] = []

    // The user has begun with the target, so nobody has to show how
    let begun = false

    // An automatic calibration takes over the window; a recenter leaves the page as it is
    const taken = $derived(calibration.job !== null && calibration.job.kind !== 'recenter')

    const instruction = $derived(
        taken || turning || tutorial.opening !== null || !tutorial.highlighting ? null : tutorial.instruction
    )
    const target = $derived(instruction ? tourTargets.get(instruction.target) : undefined)

    // A new object with every answer from the backend, but a new text only now and then
    const title = $derived(instruction?.title() ?? '')
    const detail = $derived(instruction?.detail?.() ?? '')

    /** The user has the whole dialog, and the words only say how to end it. */
    const free = $derived(instruction?.free === 'on')

    /** Whether there may be something to point at in a moment. */
    const waiting = $derived(tutorial.running && !tutorial.settingUp && tutorial.highlighting && !tutorial.over && !taken)

    // A row starts over each time it comes up, as with each camera's crop window
    const inRow = $derived(tutorial.instruction !== null && tutorial.instruction.place !== null)

    $effect(() => {
        if (!inRow) tutorial.read(0)
    })

    $effect(() => {
        if (!target) drawing = null
    })

    $effect(() => {
        if (drawing) {
            veil = drawing.veil
            dark = true
        } else if (tutorial.opening) {
            veil = dimPath({ left: 0, top: untrack(dialogOpen) ? 0 : headerHeight(), right: FAR, bottom: FAR }, [])
            dark = true
        } else if (!waiting) {
            dark = false
        } else if (!turning) {
            const timer = setTimeout(() => (dark = false), HOLD_MS)

            return () => clearTimeout(timer)
        }
    })

    $effect(() => {
        const element = words
        if (!element) return

        const again = () => measure(element)

        measure(element, title, detail, free, settings.value.fontScale)

        // The page takes a new text size after this has run, and a font file may come later still
        const handle = requestAnimationFrame(again)
        document.fonts.addEventListener('loadingdone', again)

        return () => {
            cancelAnimationFrame(handle)
            document.fonts.removeEventListener('loadingdone', again)
        }
    })

    $effect(() => {
        const element = target
        if (!element) return

        const begin = () => (begun = true)

        begun = false
        element.addEventListener('pointerdown', begin)
        element.addEventListener('keydown', begin)

        return () => {
            element.removeEventListener('pointerdown', begin)
            element.removeEventListener('keydown', begin)
        }
    })

    // Pages scroll and dialogs open without telling anyone, so the highlight looks where its target is, once a frame
    $effect(() => {
        const element = target
        if (!element) return

        reveal(element, reducedMotion() ? 'auto' : 'smooth')

        const header = headerHeight()

        let handle = requestAnimationFrame(function follow() {
            handle = requestAnimationFrame(follow)

            const next = draw(element, header)

            if (JSON.stringify(next) !== JSON.stringify(drawing)) drawing = next
        })

        return () => cancelAnimationFrame(handle)
    })

    /** Try the words at each width. What they depend on is only named, so that a change of it measures them again. */
    function measure(element: HTMLElement, ..._depends: unknown[]) {
        const { cssText } = element.style

        element.style.width = 'max-content'

        sizes = (free ? [...WIDTHS, BESIDE] : WIDTHS).map(width => {
            element.style.maxWidth = `${width}rem`

            // Up, since a line that lacks part of a pixel would break
            return { width: Math.ceil(contentWidth(element)), height: Math.ceil(element.getBoundingClientRect().height) }
        })

        element.style.cssText = cssText
    }

    /** How wide the lines and the buttons are. Text that wraps leaves its box wider than its longest line. */
    function contentWidth(element: HTMLElement): number {
        const range = document.createRange()

        const rights = [...element.children].flatMap(child => {
            range.selectNodeContents(child)

            return [...range.getClientRects()].map(rect => rect.right)
        })

        return Math.max(0, ...rights) - element.getBoundingClientRect().left
    }

    function draw(element: Element, header: number): Drawing | null {
        // Behind a dialog the target cannot be used, and an open list or popover would lie under the veil
        const covered = [...document.querySelectorAll('.lt-dialog')].some(dialog => !dialog.contains(element))
        const listOpen = document.querySelector('[data-bits-floating-content-wrapper]:not(:has([data-tooltip-content]))') !== null

        // The title strip stays free, since it holds the window's own buttons; a dialog has already covered it
        const inDialog = element.closest('.lt-dialog') !== null
        const veiled = { left: 0, top: inDialog ? 0 : header, right: innerWidth, bottom: innerHeight }

        const area = { left: 0, top: header, right: innerWidth, bottom: innerHeight - tutorial.room }

        const part = visiblePart(element)
        const seen = part && intersection(part, grow(area, -RING_GAP - EDGE_GAP))

        if (covered || listOpen || seen === null || !mostlyVisible(element, seen)) return null

        const ring = rounded(grow(seen, RING_GAP))
        const around = (names: readonly TourTarget[]) =>
            litElements(element, names)
                .flatMap(each => visiblePart(each) ?? [])
                .map(rect => rounded(grow(rect, LIT_GAP)))

        const { lit = [], litLess = null } = instruction ?? {}
        const found = placeOnDark(ring, litLess ? [around(lit), around(litLess)] : [around(lit)], sizes, area)

        const holes = mergeRects([rounded(grow(seen, LIT_GAP)), ...found.lit].flatMap(rect => intersection(rect, veiled) ?? []))
        const place = rounded(found.words)
        const strip = { left: 0, top: 0, right: innerWidth, bottom: veiled.top }
        const onLit = holes.some(hole => intersection(place, hole) !== null)

        return {
            veil: dimPath(veiled, holes),
            ring,
            words: place,
            soft: roomAround(place, [...holes, strip], BLUR_REACH),
            onLit,
            arrow: free && onLit ? null : arrowBetween(place, ring),
            demo: demoOf(element)
        }
    }

    /** What the pointer shows on the target, if there is anything to show. */
    function demoOf(element: Element): Demo | null {
        const gesture: Gesture | undefined = instruction?.gesture

        if (gesture === undefined || free || reducedMotion()) return null

        // A press is over at once, but a slider or a box that moves already needs no example
        if (gesture !== 'press' && (begun || (gesture === 'adjust' && instruction?.ready))) return null

        return demoFor(gesture, element, visiblePart)
    }

    /** What stays lit besides the target: what the instruction names, and toasts, which a dialog covers anyway. */
    function litElements(element: Element, names: readonly TourTarget[]): Element[] {
        const dialog = element.closest('.lt-dialog')

        if (dialog && free) return [dialog]

        const named = names.flatMap(id => tourTargets.get(id) ?? [])

        return dialog ? named : [...named, ...document.querySelectorAll('[data-tour-lit]')]
    }

    function dialogOpen(): boolean {
        return document.querySelector('.lt-dialog') !== null
    }

    function headerHeight(): number {
        return parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--header-h'))
    }

    /** The part of an element its scrolling panels leave in view. */
    function visiblePart(element: Element): Rect | null {
        let part: Rect | null = element.getBoundingClientRect()

        for (let parent = element.parentElement; parent && part; parent = parent.parentElement) {
            if (getComputedStyle(parent).overflowY !== 'visible') part = intersection(part, parent.getBoundingClientRect())
        }

        return part
    }

    function reveal(element: Element, behavior: ScrollBehavior) {
        if (comfortable(element)) return

        // In a dialog no further than it takes, since what the target changes shows above it
        element.scrollIntoView({ block: element.closest('.lt-dialog') ? 'nearest' : 'center', behavior })
    }

    /** Whether all of an element is in view, with room for the line around it. */
    function comfortable(element: Element): boolean {
        const { left, top, right, bottom } = element.getBoundingClientRect()
        const seen = visiblePart(element)
        const whole = seen?.left === left && seen.top === top && seen.right === right && seen.bottom === bottom

        return whole && bottom + RING_GAP < innerHeight - tutorial.room
    }

    function mostlyVisible(element: Element, seen: Rect): boolean {
        const { width, height } = element.getBoundingClientRect()

        return seen.right - seen.left >= width * LEAST_VISIBLE && seen.bottom - seen.top >= height * LEAST_VISIBLE
    }

    /** Whole pixels, so the lines stay sharp and nothing is drawn again for a fraction. */
    function rounded({ left, top, right, bottom }: Rect): Rect {
        return { left: Math.round(left), top: Math.round(top), right: Math.round(right), bottom: Math.round(bottom) }
    }

    /** The darkened page takes no presses; the words stir instead, since they say what to do. */
    function pressVeil() {
        if (!reducedMotion()) words?.animate({ scale: [1, 1.03, 1] }, { duration: 220, easing: 'ease-out' })
    }

    /** A smaller window may leave the target out of view, and with it the words. */
    function onResize() {
        if (target) reveal(target, 'auto')
    }

    /** Escape turns the highlight off, except in a dialog, which it closes. */
    function onKeydown(event: KeyboardEvent) {
        if (event.key !== 'Escape' || event.defaultPrevented || !drawing || dialogOpen()) return

        tutorial.highlighting = false
    }
</script>

<svelte:window onkeydown={onKeydown} onresize={onResize} />

<!-- Only what is dark takes the pointer; it has holes where the page can be used -->
<svg class="veil" class:dark aria-hidden="true" data-tour-layer>
    <!-- A press on it keeps the focus where it is, as in the field to fill in -->
    <path
        d={veil}
        fill-rule="evenodd"
        role="presentation"
        onpointerdown={pressVeil}
        onmousedown={event => event.preventDefault()}
    />
</svg>

<!--
    Always there, so a screen reader hears each new instruction. Presses in it must not close the dialog it leads through.
    Without room beside a dialog the user has as a whole, the line around its button has to do.
-->
<aside
    class="place"
    class:hidden={!instruction || !drawing || (free && drawing.onLit)}
    style:left="{drawing?.words.left ?? 0}px"
    style:top="{drawing?.words.top ?? 0}px"
    style:width={drawing ? `${drawing.words.right - drawing.words.left}px` : undefined}
    aria-label={m.tutorial_title()}
    aria-live="polite"
    data-tour-layer
>
    {#if instruction}
        {@const { place, extra, ready } = instruction}

        <!-- Each instruction comes in anew -->
        {#key `${instruction.target} ${free}`}
            {#each BLURS as blur, index (blur)}
                <div
                    class="ground"
                    class:solid={drawing?.onLit}
                    style:--blur="{blur}px"
                    style:--out={1 - index / 5}
                    style:--left="{drawing?.soft.left ?? 0}px"
                    style:--top="{drawing?.soft.top ?? 0}px"
                    style:--right="{drawing?.soft.right ?? 0}px"
                    style:--bottom="{drawing?.soft.bottom ?? 0}px"
                ></div>
            {/each}

            <div class="words" class:hidden={!drawing} bind:this={words}>
                <p class="title"><Emphasis text={title} /></p>

                {#if detail}
                    <p class="detail"><Emphasis text={detail} /></p>
                {/if}

                {#if free}
                    <div class="actions">
                        <Button size="lg" onclick={() => tutorial.workFreely(false)}>{m.tutorial_back()}</Button>
                    </div>
                {:else if place || extra}
                    <div class="actions">
                        {#if place && place.index > 0}
                            <Button size="lg" onclick={() => tutorial.read(place.index - 1)}>{m.tutorial_back()}</Button>
                        {/if}

                        <!-- The last one of a row points at the button that ends it. Gold says it is time to go on. -->
                        {#if place && place.index < place.count - 1}
                            <Button
                                size="lg"
                                variant={ready ? 'primary' : 'secondary'}
                                onclick={() => tutorial.read(place.index + 1)}
                            >
                                {m.tutorial_next()}
                            </Button>
                        {:else if extra}
                            <Button size="lg" variant="primary" onclick={() => tutorial.next()}>{m.tutorial_next()}</Button>
                        {/if}

                        {#if place && instruction.free === 'offered'}
                            <Button size="lg" onclick={() => tutorial.workFreely(true)}>
                                {place.index < place.count - 1 ? m.tour_details_skip() : m.tour_edit_more()}
                            </Button>
                        {/if}
                    </div>
                {/if}
            </div>
        {/key}
    {/if}
</aside>

{#if drawing}
    {@const { ring, arrow, demo } = drawing}

    <!-- After the words, or the blur behind them would reach these too -->
    {#key instruction?.target}
        <svg class="ring" class:free aria-hidden="true">
            <rect
                x={ring.left}
                y={ring.top}
                width={ring.right - ring.left}
                height={ring.bottom - ring.top}
                rx={LIT_RADIUS + RING_GAP - LIT_GAP}
            />
        </svg>

        {#if arrow}
            <svg class="arrow" class:free aria-hidden="true">
                <path d={arrow.line} />
                <path d={arrow.head} />
            </svg>
        {/if}

        {#if demo}
            <PointerDemo {demo} />
        {/if}
    {/key}
{/if}

<style>
    /*
     * Above dialogs (41) and menus (50), since the tutorial leads into them, but under the row of icons (55) and the
     * calibration overlay (60). An open dialog turns the pointer off for the rest of the app, but not here.
     */
    .veil,
    .ring,
    .arrow,
    .place {
        position: fixed;
        z-index: 54;
    }

    .veil,
    .ring,
    .arrow {
        inset: 0;
        width: 100%;
        height: 100%;
        pointer-events: none;
    }

    .veil {
        visibility: hidden;
        opacity: 0;
        transition:
            opacity 220ms var(--ease),
            visibility 0s 220ms;
        /* Its own layer in a page change, or the new page would come up over it */
        view-transition-name: tutorial-veil;

        & path {
            fill: var(--tour-veil);
        }

        &.dark {
            visibility: visible;
            opacity: 1;
            transition-delay: 0s;

            & path {
                pointer-events: auto;
            }
        }
    }

    .ring,
    .arrow {
        animation: appear 260ms var(--ease);
    }

    .ring rect {
        fill: none;
        stroke: var(--tour-line);
        stroke-width: 1.5;
        stroke-dasharray: 6 5;
    }

    /* On the dialog instead of on the dark */
    .ring.free rect {
        stroke: var(--ink);
    }

    .arrow path {
        fill: none;
        stroke: var(--tour-ink);
        stroke-width: 4;
        stroke-linecap: round;
        stroke-linejoin: round;
    }

    /* Its head reaches onto the dialog, which may be as white as it is */
    .arrow.free {
        filter: drop-shadow(0 0 2px var(--tour-dark));
    }

    .place {
        pointer-events: auto;

        &.hidden {
            visibility: hidden;
        }
    }

    /*
     * What shows through the veil would run into the letters, so it is blurred behind them. That keeps the colour the dark
     * has there, which in a light palette is far from black. It stays off what is lit, or that would be blurred into it.
     * Not part of the words: their fading in would hide the page from the blur.
     */
    .ground {
        /* Each layer fades in over this part of the way, and the last one is whole where the words begin */
        --fade: 0.4;

        position: absolute;
        inset: calc(var(--top) * -1 * var(--out)) calc(var(--right) * -1 * var(--out)) calc(var(--bottom) * -1 * var(--out))
            calc(var(--left) * -1 * var(--out));
        backdrop-filter: blur(var(--blur));
        mask-image:
            linear-gradient(
                to right,
                transparent,
                black calc(var(--left) * var(--fade)),
                black calc(100% - var(--right) * var(--fade)),
                transparent
            ),
            linear-gradient(
                to bottom,
                transparent,
                black calc(var(--top) * var(--fade)),
                black calc(100% - var(--bottom) * var(--fade)),
                transparent
            );
        mask-composite: intersect;
        pointer-events: none;
        animation: appear 260ms var(--ease);

        &.solid {
            background: var(--tour-shade);
        }
    }

    /* Straight on the dark, in colours that do not follow the palette, since the dark does not either */
    .words {
        position: relative;
        display: grid;
        gap: var(--s-2);
        min-width: min-content;
        color: var(--tour-ink);

        /* It comes in once its place is known */
        &:not(.hidden) {
            animation: settle 260ms var(--ease);
        }
    }

    .title {
        font-family: var(--font-display);
        font-size: 3rem;
        font-weight: 500;
        letter-spacing: -0.02em;
        line-height: 1.25;
        text-wrap: balance;
        word-break: keep-all;
        overflow-wrap: anywhere;

        /* Gold is what to act on, often the name on a button, so it stays in one piece */
        & :global(strong) {
            color: var(--star);
            font-weight: 700;
            white-space: nowrap;
        }
    }

    .detail {
        max-width: 36rem;
        color: var(--tour-ink-dim);
        font-size: 1.35rem;
        text-wrap: pretty;
        word-break: keep-all;
        overflow-wrap: anywhere;

        & :global(strong) {
            color: var(--tour-ink);
            font-weight: 700;
        }
    }

    .actions {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);
        margin-top: var(--s-2);
    }

    @keyframes appear {
        from {
            opacity: 0;
        }
    }

    @keyframes settle {
        from {
            opacity: 0;
            transform: translateY(12px);
        }
    }
</style>
