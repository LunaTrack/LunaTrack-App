<script lang="ts">
    import type { Domain } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { domainRange, formatSigned } from '$lib/state/calibration'
    import { moveHandle, nearestHandle, parseValue, type Range } from './range-edit'

    interface Props {
        /** Value range of the axis; unit fills from its minimum, signed from the centre. */
        domain: Domain
        /** The two handles; without it the bar is a read-only meter. */
        range?: Range
        /** The newest raw value (grey lane) and the value after the whole pipeline (white lane). */
        live?: { raw: number; final: number } | null
        disabled?: boolean
        /** Accessible name of the bar. */
        label: string
        /** Called with the sorted handle values on every step of a drag, key press or edit, before it is final. */
        onInput?: (range: Range) => void
        /** Called with the sorted handle values once a drag, key press or typed value is over. */
        onCommit?: (range: Range) => void
        /** Text of a value in the readout, the bubbles and for screen readers, for example "0.25". */
        format?: (value: number) => string
        /** Output bounds; the white lane is hatched outside them, where the final value can never go. */
        clamp?: Range
    }

    let {
        domain,
        range,
        live = null,
        disabled = false,
        label,
        onInput,
        onCommit,
        format = v => formatSigned(v),
        clamp: outputBounds
    }: Props = $props()

    /** The lower and the upper handle. */
    const INDEXES = [0, 1] as const

    /** Grid of the handles, and the smallest gap between them. */
    const STEP = 0.005

    /** How close, in rem, a press must be to a handle to grab it where it was touched instead of moving it to the pointer. */
    const REACH_REM = 1.1

    const bounds = $derived(domainRange(domain))
    const [min, max] = $derived(bounds)

    // While a handle is dragged or nudged the bar follows the pointer; the parent confirms it at the end.
    let dragged = $state.raw<Range | null>(null)

    /** The handle under the pointer, or null. */
    let active = $state<0 | 1 | null>(null)

    /** Distance from the grabbed handle to the pointer, so the handle follows without jumping. */
    let grab = 0

    /** The handle whose value is being typed in its bubble, or null. */
    let editing = $state<0 | 1 | null>(null)
    let draft = $state('')

    let track = $state<HTMLElement>()
    let handleEls = $state<HTMLElement[]>([])

    const handles = $derived(dragged ?? range)

    function clamp(v: number): number {
        return Math.min(max, Math.max(min, v))
    }

    /** Position of a value on the track, 0 to 1. */
    function fraction(v: number): number {
        return (clamp(v) - min) / (max - min)
    }

    /** Where a fill starts and ends, as fractions of the track; signed bars start at the centre. */
    function span(v: number): { from: number; to: number } {
        const origin = domain === 'signed' ? fraction(0) : 0
        const end = fraction(v)

        return { from: Math.min(origin, end), to: Math.max(origin, end) }
    }

    // Hatched only where the clamp actually cuts the track.
    const dead = $derived(outputBounds ? { lo: fraction(outputBounds[0]), hi: fraction(outputBounds[1]) } : null)

    const raw = $derived(live ? span(live.raw) : null)
    const final = $derived(live ? span(live.final) : null)

    /** Value under a pointer position. */
    function pointerValue(clientX: number): number {
        const rect = track!.getBoundingClientRect()

        return min + ((clientX - rect.left) / rect.width) * (max - min)
    }

    /** Show a new position and tell the parent, which previews it. */
    function emit(next: Range) {
        if (handles && next[0] === handles[0] && next[1] === handles[1]) return

        dragged = next
        onInput?.(next)
    }

    /** The position is final: hand it over and show the parent's answer again. */
    function commit() {
        const done = dragged
        dragged = null

        if (done) onCommit?.(done)
    }

    function onpointerdown(event: PointerEvent) {
        if (disabled || !handles || !track || event.button !== 0) return

        // The bubble is a button of its own
        if ((event.target as Element).closest('.bubble')) return

        const value = pointerValue(event.clientX)
        const index = nearestHandle(handles, value)

        // Close to a handle: keep the offset, so grabbing its edge does not move it. Elsewhere: it jumps to the pointer.
        const rect = track.getBoundingClientRect()
        const away = Math.abs(event.clientX - (rect.left + fraction(handles[index]) * rect.width))
        const reach = REACH_REM * parseFloat(getComputedStyle(document.documentElement).fontSize)
        grab = away <= reach ? value - handles[index] : 0

        active = index
        ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
        handleEls[index]?.focus({ preventScroll: true })

        if (grab === 0) emit(moveHandle(handles, index, value, bounds, STEP))
    }

    function onpointermove(event: PointerEvent) {
        if (active === null || !handles) return

        emit(moveHandle(handles, active, pointerValue(event.clientX) - grab, bounds, STEP))
    }

    function onpointerend() {
        if (active === null) return

        active = null
        commit()
    }

    function onkeydown(event: KeyboardEvent, index: 0 | 1) {
        if (disabled || !handles) return

        if (event.key === 'Enter') {
            event.preventDefault()
            startEdit(index)

            return
        }

        const jumps: Record<string, number> = {
            ArrowLeft: -1,
            ArrowDown: -1,
            ArrowRight: 1,
            ArrowUp: 1,
            PageDown: -10,
            PageUp: 10
        }

        let target: number
        if (event.key in jumps) target = handles[index] + jumps[event.key] * (event.shiftKey ? 10 : 1) * STEP
        else if (event.key === 'Home') target = min
        else if (event.key === 'End') target = max
        else return

        event.preventDefault()
        emit(moveHandle(handles, index, target, bounds, STEP))
    }

    // A held key moves the handle many times; the value is final when the key comes up or focus leaves.
    function settleKeys() {
        if (active === null && editing === null) commit()
    }

    function startEdit(index: 0 | 1) {
        if (disabled || !handles) return

        draft = handles[index].toFixed(2)
        editing = index
    }

    function commitEdit() {
        if (editing === null || !handles) return

        const index = editing
        editing = null

        const value = parseValue(draft)
        if (value === null) return

        // Ordered against the other handle, like a drag
        emit(moveHandle(handles, index, value, bounds, STEP))
        commit()
    }

    function onEditKey(event: KeyboardEvent) {
        if (event.key !== 'Enter' && event.key !== 'Escape') return

        event.preventDefault()

        // The typed field disappears, so focus goes back to its handle
        const index = editing
        if (event.key === 'Enter') commitEdit()
        else editing = null

        if (index !== null) handleEls[index]?.focus({ preventScroll: true })
    }

    function focusSelect(node: HTMLInputElement) {
        node.focus()
        node.select()
    }
</script>

{#snippet lanes()}
    <!-- The live lanes update every frame: only custom properties change, nothing transitions or lays out -->
    <span class="lanes" aria-hidden="true">
        {#if domain === 'signed'}<span class="centre"></span>{/if}

        <span class="lane">
            {#if raw}<span class="fill raw" style:--from={raw.from} style:--to={raw.to}></span>{/if}
        </span>

        <span class="lane output">
            <!-- The clamp limits the output only, so its dead zones sit in the white lane -->
            {#if dead}
                {#if dead.lo > 0}<span class="dead" style:--from={0} style:--to={dead.lo}></span>{/if}
                {#if dead.hi < 1}<span class="dead" style:--from={dead.hi} style:--to={1}></span>{/if}
            {/if}

            {#if final}<span class="fill calib" style:--from={final.from} style:--to={final.to}></span>{/if}
        </span>
    </span>
{/snippet}

<div class="rangebar" class:disabled>
    {#if handles}
        <!-- Pointer input for the whole bar; the handles inside are the keyboard and screen reader path -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
            class="hit"
            {onpointerdown}
            {onpointermove}
            onpointerup={onpointerend}
            onpointercancel={onpointerend}
            onlostpointercapture={onpointerend}
        >
            <div class="track" bind:this={track}>
                {@render lanes()}
            </div>

            {#each INDEXES as index (index)}
                {@const value = handles[index]}

                <div
                    class="hold"
                    class:active={active === index}
                    class:editing={editing === index}
                    class:still={dragged !== null}
                    style:--pos={fraction(value)}
                >
                    <div
                        class="handle"
                        bind:this={handleEls[index]}
                        role="slider"
                        tabindex={disabled ? -1 : 0}
                        aria-label={index === 0 ? m.calib_handle_low({ label }) : m.calib_handle_high({ label })}
                        aria-disabled={disabled}
                        aria-valuemin={index === 0 ? min : handles[0] + STEP}
                        aria-valuemax={index === 0 ? handles[1] - STEP : max}
                        aria-valuenow={value}
                        aria-valuetext={format(value)}
                        onkeydown={event => onkeydown(event, index)}
                        onkeyup={settleKeys}
                        onblur={settleKeys}
                    >
                        <!-- A sign post pointing down at the value; the stroke in the fill colour rounds its corners -->
                        <svg class="wedge" viewBox="0 0 10 14" aria-hidden="true">
                            <path d="M1.5 1.5 H8.5 V8.6 L5 12.5 L1.5 8.6 Z" />
                        </svg>
                    </div>

                    <div class="bubble">
                        {#if editing === index}
                            <span class="chip typing">
                                <input
                                    class="num"
                                    type="text"
                                    inputmode="decimal"
                                    aria-label={index === 0 ? m.calib_handle_low({ label }) : m.calib_handle_high({ label })}
                                    bind:value={draft}
                                    use:focusSelect
                                    onkeydown={onEditKey}
                                    onblur={commitEdit}
                                />
                            </span>
                        {:else}
                            <button
                                type="button"
                                class="chip num"
                                tabindex="-1"
                                title={m.calib_bubble_edit()}
                                {disabled}
                                onclick={() => startEdit(index)}
                            >
                                {format(value)}
                            </button>
                        {/if}
                    </div>
                </div>
            {/each}
        </div>
    {:else}
        <div
            class="hit"
            role="meter"
            aria-label={label}
            aria-valuemin={min}
            aria-valuemax={max}
            aria-valuenow={live ? clamp(live.final) : undefined}
            aria-valuetext={live ? format(live.final) : undefined}
        >
            <div class="track" bind:this={track}>
                {@render lanes()}
            </div>
        </div>
    {/if}

    <!-- Always present with a fixed width, so the bar never resizes with the number -->
    <span class="readout num" aria-hidden="true">{live ? format(live.final) : ''}</span>
</div>

<style>
    .rangebar {
        --bar-h: 1.1rem;
        --pad: 0.2rem;
        --wedge-w: 1rem;
        --wedge-h: 1.4rem;
        --hit-w: 2.2rem;

        display: flex;
        align-items: flex-end;
        gap: var(--s-3);

        &.disabled {
            opacity: 0.4;
        }
    }

    /* The press area takes the whole bar and the room above it that the handles stand in */
    .hit {
        position: relative;
        flex: 1;
        min-width: 0;
        padding-top: var(--wedge-h);
        touch-action: none;
    }

    .track {
        height: var(--bar-h);
        padding: var(--pad);
        border-radius: var(--r-pill);
        background: var(--void);
    }

    /* Two separated lanes with inner padding: raw on top (1 part), calibrated below (2 parts) */
    .lanes {
        position: relative;
        display: grid;
        grid-template-rows: 1fr 2fr;
        gap: 0.1rem;
        height: 100%;
    }

    .lane {
        position: relative;
    }

    /* Rounded like the fills, so a dead zone at the end of the track follows the pill */
    .output {
        overflow: hidden;
        border-radius: var(--r-pill);
    }

    /* Faint diagonal stripes: a place the final value cannot reach */
    .dead {
        position: absolute;
        inset-block: 0;
        left: calc(var(--from) * 100%);
        right: calc((1 - var(--to)) * 100%);
        /* A gradient re-rasterises every stripe and rounds each one differently, so the widths wobble.
           One small SVG tile, repeated, is drawn once and every stripe is the same; it is a mask so the
           colour can still come from a token. The tile's three segments line up across tile borders. */
        background: color-mix(in oklab, var(--ink) 30%, transparent);
        mask-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='6' height='6'%3E%3Cpath d='M0 6L6 0M-1 1L1 -1M5 7L7 5' stroke='black' stroke-width='1.4'/%3E%3C/svg%3E");
        mask-size: 6px 6px;
        mask-repeat: repeat;
    }

    /* Each lane is clipped to a pill from its start to its end, so both ends stay round at any length */
    .fill {
        position: absolute;
        inset: 0;
        border-radius: var(--r-pill);
        clip-path: inset(0 calc((1 - var(--to)) * 100%) 0 calc(var(--from) * 100%) round 999px);

        &.raw {
            /* Barely visible: it only has to show where calibration changed the value */
            background: color-mix(in oklab, var(--ink) 50%, transparent);
        }

        &.calib {
            background: var(--calib);
        }
    }

    .centre {
        position: absolute;
        inset-block: -0.1rem;
        left: 50%;
        width: 1px;
        background: var(--ink-faint);
        opacity: 0.5;
    }

    /* Anchor of a handle on the track; the pieces hang off it so the position is set once */
    .hold {
        position: absolute;
        top: 0;
        bottom: 0;
        left: calc(var(--pos) * 100%);
        z-index: 1;
        width: 0;
        /* A value set from elsewhere, as by Reset, is glided to; the user's own moves are followed at once */
        transition: left var(--t-mid) var(--ease);

        &.still,
        &.active {
            transition: none;
        }

        /* The bubble of the touched handle may overlap the bar above, so it also goes in front of it */
        &:hover,
        &:focus-within,
        &.active,
        &.editing {
            z-index: 3;
        }
    }

    /* Tall and wide invisible target around the small wedge */
    .handle {
        position: absolute;
        top: 0;
        bottom: 0;
        left: calc(var(--hit-w) / -2);
        display: flex;
        justify-content: center;
        width: var(--hit-w);
        cursor: grab;
        outline: none;
    }

    .hold.active .handle {
        cursor: grabbing;
    }

    /* A downward sign post standing on the track */
    .wedge {
        flex: none;
        width: var(--wedge-w);
        height: var(--wedge-h);
        overflow: visible;
        transform-origin: 50% 100%;
        transition: scale var(--t-quick) var(--ease);

        & path {
            fill: var(--star-deep);
            stroke: var(--star-deep);
            stroke-width: 1.5;
            stroke-linejoin: round;
            transition:
                fill var(--t-quick) var(--ease),
                stroke var(--t-quick) var(--ease);
        }
    }

    .handle:hover .wedge,
    .hold.active .wedge {
        scale: 1.1;
    }

    /* Focus is shown by tone, which reads better on a small shape than an outline */
    .handle:focus-visible .wedge path {
        fill: var(--ink);
        stroke: var(--ink);
    }

    /* The bubble sits above the wedge; its bottom padding keeps the pointer inside the handle while it moves up */
    .bubble {
        position: absolute;
        bottom: 100%;
        left: 0;
        padding-bottom: 0.3rem;
        translate: -50% 0;
        transform-origin: 50% 100%;
        opacity: 0;
        scale: 0.9;
        pointer-events: none;
        transition:
            opacity var(--t-quick) var(--ease),
            scale var(--t-quick) var(--ease);
    }

    .hold:hover .bubble,
    .hold:focus-within .bubble,
    .hold.active .bubble,
    .hold.editing .bubble {
        opacity: 1;
        scale: 1;
        pointer-events: auto;
    }

    .chip {
        display: block;
        min-width: 3.4rem;
        padding: 0.15rem var(--s-2);
        border: 0;
        border-radius: var(--r-control);
        background: var(--twilight-hi);
        box-shadow: var(--lift);
        color: var(--ink);
        font-size: var(--fs-xs);
        text-align: center;
        cursor: text;

        &.typing:has(input:focus) {
            outline: 2px solid var(--moon);
        }
    }

    .chip input {
        width: 4.2ch;
        padding: 0;
        border: 0;
        background: transparent;
        font-size: inherit;
        text-align: center;
        outline: none;
    }

    /* A fixed width that fits "−0.00", so the bar next to it never changes size */
    .readout {
        display: flex;
        flex: none;
        align-items: center;
        justify-content: flex-end;
        width: 5.5ch;
        height: var(--bar-h);
        color: var(--ink-dim);
        font-size: var(--fs-xs);
    }
</style>
