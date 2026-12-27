<script lang="ts">
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import { scaleLinear } from 'd3-scale'
    import { onMount } from 'svelte'
    import { sampleCurve } from '$lib/api/commands'
    import type { Domain, Point, Preset } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { debounce } from '$lib/debounce'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { domainRange } from '$lib/state/calibration'
    import { Button, IconButton, Menu, Switch } from '$lib/ui'
    import CopyPaste from './CopyPaste.svelte'
    import {
        insertAtWidestGap,
        insertPoint,
        insertSymmetric,
        insertSymmetricAtWidestGap,
        interpolate,
        isOrigin,
        linearCurve,
        movePoint,
        moveSymmetric,
        removePoint,
        removeSymmetric,
        symmetrize
    } from './curve-edit'

    interface Props {
        /** Value range of the axis, for both input and output. */
        domain: Domain
        /** The committed curve points, ordered by x. */
        points: Point[]
        /** The live input (centered) and its place on the curve (mapped and clamped, before the filter and the blend). */
        live?: { x: number; y: number } | null
        /** Called with the whole new point list on every step of a drag or nudge, before it is final. */
        onInput?: (points: Point[]) => void
        /** Called with the whole new point list once an edit is done. */
        onCommit: (points: Point[]) => void
        /** Output bounds; the clamped curve is drawn dashed under the curve itself. */
        clamp?: [number, number]
        /** Signed axes only: edits keep the curve point-symmetric through the origin. */
        symmetric?: boolean
        /** Called when the symmetry switch is flipped, with the curve to use from then on. */
        onSymmetricChange?: (symmetric: boolean, points: Point[]) => void
    }

    let { domain, points, live = null, onInput, onCommit, clamp, symmetric = false, onSymmetricChange }: Props = $props()

    /** Arrow key step in domain units; Shift multiplies it. */
    const NUDGE = 0.01
    const NUDGE_FAST = 5

    /** Quiet time after the last arrow key before the nudges are committed. */
    const NUDGE_COMMIT_MS = 400

    const POINT_RADIUS = 6

    /** Samples of the curve line. */
    const SAMPLES = 128

    let svg: SVGSVGElement

    // Side of the square in pixels; the viewBox follows it, so points keep their pixel size.
    let size = $state(240)

    /** The points while they are being dragged or nudged; null when the committed ones are shown. */
    let working = $state.raw<Point[] | null>(null)

    let dragging = $state<number | null>(null)

    /** The smooth line the backend draws through the points. */
    let samples = $state.raw<Point[]>([])

    let presets = $state.raw<Preset[]>([])

    const shown = $derived(working ?? points)
    const [lo, hi] = $derived(domainRange(domain))

    // Symmetry only means something when the domain has a centre to mirror through.
    const mirrored = $derived(symmetric && domain === 'signed')
    const pad = POINT_RADIUS + 4

    const xs = $derived(
        scaleLinear()
            .domain([lo, hi])
            .range([pad, size - pad])
    )
    const ys = $derived(
        scaleLinear()
            .domain([lo, hi])
            .range([size - pad, pad])
    )

    // Until the first answer arrives the points themselves are the best guess of the line.
    const curve = $derived(samples.length > 0 ? samples : shown)
    const line = $derived(curve.map(p => `${xs(p.x)},${ys(p.y)}`).join(' '))

    // What the axis really outputs: the curve cut at the clamp bounds. Drawing only; the backend clamps the value.
    const clampedLine = $derived(
        clamp ? curve.map(p => `${xs(p.x)},${ys(Math.min(clamp[1], Math.max(clamp[0], p.y)))}`).join(' ') : null
    )

    const quarters = $derived([0, 0.25, 0.5, 0.75, 1].map(f => lo + f * (hi - lo)))

    onMount(() => {
        const observer = new ResizeObserver(() => (size = svg.clientWidth || size))
        observer.observe(svg)
        size = svg.clientWidth || size

        return () => observer.disconnect()
    })

    $effect(() => {
        const domainNow = domain

        calibration.loadPresets(domainNow).then(list => {
            if (domain === domainNow) presets = list
        })
    })

    // One request per frame at most while dragging; an answer for older points is dropped.
    let requestId = 0

    $effect(() => {
        const current = shown
        const domainNow = domain

        const frame = requestAnimationFrame(async () => {
            const id = ++requestId

            try {
                const answer = await sampleCurve(current, domainNow, SAMPLES)
                if (id === requestId) samples = answer
            } catch {
                // The line keeps its last shape.
            }
        })

        return () => cancelAnimationFrame(frame)
    })

    const commitNudges = debounce(() => finish(), NUDGE_COMMIT_MS)

    // Leaving mid-nudge must not lose the last value.
    $effect(() => () => commitNudges.flush())

    /** Hand the working points to the parent and show its answer again. */
    function finish() {
        const done = working
        working = null

        if (done) onCommit(done)
    }

    /** Pointer position as a point of the domain. */
    function toData(event: PointerEvent | MouseEvent): Point {
        const rect = svg.getBoundingClientRect()
        const scale = size / rect.width

        return {
            x: xs.invert((event.clientX - rect.left) * scale),
            y: ys.invert((event.clientY - rect.top) * scale)
        }
    }

    function onPointDown(event: PointerEvent, index: number) {
        if (event.button !== 0) return

        ;(event.currentTarget as SVGElement).setPointerCapture(event.pointerId)
        dragging = index
    }

    function onPointMove(event: PointerEvent, index: number) {
        if (dragging !== index) return

        const to = toData(event)
        working = mirrored ? moveSymmetric(shown, index, to, domain) : movePoint(shown, index, to, domain)
        onInput?.(working)
    }

    function onPointUp(index: number) {
        if (dragging !== index) return

        dragging = null
        finish()
    }

    function remove(index: number) {
        commitNudges.flush()

        const next = mirrored ? removeSymmetric(shown, index) : removePoint(shown, index)
        if (next !== shown) onCommit(next)
    }

    function onPointKey(event: KeyboardEvent, index: number) {
        if (event.key === 'Delete' || event.key === 'Backspace') {
            event.preventDefault()
            remove(index)

            return
        }

        const step = NUDGE * (event.shiftKey ? NUDGE_FAST : 1)
        const moves: Record<string, [number, number]> = {
            ArrowLeft: [-step, 0],
            ArrowRight: [step, 0],
            ArrowUp: [0, step],
            ArrowDown: [0, -step]
        }
        const move = moves[event.key]
        if (!move) return

        event.preventDefault()
        const point = shown[index]
        const to = { x: point.x + move[0], y: point.y + move[1] }
        working = mirrored ? moveSymmetric(shown, index, to, domain) : movePoint(shown, index, to, domain)
        onInput?.(working)
        commitNudges()
    }

    function onAdd(event: MouseEvent) {
        // Double-clicking a point is not an add
        if ((event.target as Element).closest('.point')) return

        const point = toData(event)
        const next = mirrored ? insertSymmetric(shown, point, domain) : insertPoint(shown, point, domain)
        if (next !== shown) onCommit(next)
    }

    function addAtWidestGap() {
        const source = samples.length > 0 ? samples : shown
        const yAt = (x: number) => interpolate(source, x)
        const next = mirrored ? insertSymmetricAtWidestGap(shown, yAt, domain) : insertAtWidestGap(shown, yAt, domain)

        if (next !== shown) onCommit(next)
    }

    function choosePreset(id: string) {
        const preset = presets.find(p => p.id === id)

        if (preset) onCommit(mirrored ? symmetrize(preset.points) : preset.points)
    }

    // Switching symmetry on mirrors the right half at once, so the picture matches what the backend keeps.
    function setSymmetric(next: boolean) {
        commitNudges.flush()
        onSymmetricChange?.(next, next ? symmetrize(shown) : shown)
    }

    function reset() {
        const straight = linearCurve(domain)

        onCommit(mirrored ? symmetrize(straight) : straight)
    }

    const fmt = (v: number) => v.toFixed(2)
</script>

<div class="editor">
    <div class="body">
        <!-- Double-clicking empty space adds a point; keyboard users have the Add point button instead -->
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <svg bind:this={svg} viewBox="0 0 {size} {size}" role="group" aria-label={m.calib_graph_label()} ondblclick={onAdd}>
            {#each quarters as q (q)}
                <line class="grid" x1={xs(q)} y1={ys(lo)} x2={xs(q)} y2={ys(hi)} />
                <line class="grid" x1={xs(lo)} y1={ys(q)} x2={xs(hi)} y2={ys(q)} />
            {/each}

            <line class="diagonal" x1={xs(lo)} y1={ys(lo)} x2={xs(hi)} y2={ys(hi)} />

            <!-- The real output (clamped) is solid; the curve as drawn by its points is dashed under it,
             so the dashes only show where the clamp cuts the curve off -->
            {#if clampedLine}
                <polyline class="curve unclamped" points={line} />
                <polyline class="curve" points={clampedLine} />
            {:else}
                <polyline class="curve" points={line} />
            {/if}

            {#if live}
                <line class="marker" x1={xs(live.x)} y1={ys(lo)} x2={xs(live.x)} y2={ys(hi)} />
                <circle class="live" cx={xs(live.x)} cy={ys(live.y)} r="4" />
            {/if}

            {#each shown as point, index (index)}
                <circle
                    class="point"
                    class:active={dragging === index}
                    class:fixed={mirrored && isOrigin(point)}
                    cx={xs(point.x)}
                    cy={ys(point.y)}
                    r={POINT_RADIUS}
                    tabindex="0"
                    role="slider"
                    aria-label={m.calib_graph_point({ number: index + 1 })}
                    aria-valuemin={lo}
                    aria-valuemax={hi}
                    aria-valuenow={point.y}
                    aria-valuetext={m.calib_graph_point_value({ x: fmt(point.x), y: fmt(point.y) })}
                    onpointerdown={event => onPointDown(event, index)}
                    onpointermove={event => onPointMove(event, index)}
                    onpointerup={() => onPointUp(index)}
                    onpointercancel={() => {
                        dragging = null
                        working = null
                    }}
                    oncontextmenu={event => {
                        event.preventDefault()
                        remove(index)
                    }}
                    onkeydown={event => onPointKey(event, index)}
                />
            {/each}
        </svg>

        <div class="toolbar">
            <div class="adding">
                <Menu
                    label={m.calib_graph_preset()}
                    options={presets.map(p => ({ value: p.id, label: layoutLabel(p.labelKey) }))}
                    disabled={presets.length === 0}
                    onSelect={choosePreset}
                />

                <Button size="sm" variant="quiet" onclick={addAtWidestGap}>{m.calib_graph_add_point()}</Button>
            </div>

            {#if domain === 'signed' && onSymmetricChange}
                <label class="symmetric">
                    <Switch checked={symmetric} onCheckedChange={setSymmetric} />
                    {m.calib_graph_symmetric()}
                </label>
            {/if}

            <span class="tools">
                <!-- A pasted curve follows this editor's symmetry, like a preset does -->
                <CopyPaste
                    kind="curve"
                    {domain}
                    label={m.calib_graph_heading()}
                    value={shown}
                    onPaste={pasted => onCommit(mirrored ? symmetrize(pasted) : pasted)}
                />

                <IconButton size="sm" aria-label={m.calib_graph_reset()} onclick={reset}>
                    <RotateCcw size="1em" aria-hidden="true" />
                </IconButton>
            </span>
        </div>
    </div>
</div>

<style>
    .editor {
        container-type: inline-size;
    }

    /* Square, so its width is capped: any larger and it dwarfs the controls. The spare width goes evenly to both sides */
    .body {
        display: grid;
        gap: var(--s-2);
        max-width: 28rem;
        margin-inline: auto;
    }

    .tools {
        display: inline-flex;
        align-items: center;
        gap: var(--s-1);
    }

    .adding {
        display: flex;
        align-items: center;
        gap: var(--s-2);
    }

    /* Narrow: two fixed lines, so both axes of a side look the same instead of each wrapping where it happens to */
    .toolbar {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        align-items: center;
        gap: var(--s-2);
    }

    .adding {
        grid-column: 1 / -1;
    }

    /* Wide enough for one line */
    @container (min-width: 27rem) {
        .toolbar {
            display: flex;
        }

        .tools {
            margin-left: auto;
        }
    }

    svg {
        display: block;
        width: 100%;
        aspect-ratio: 1;
        border-radius: var(--r-control);
        background: var(--void);
        touch-action: none;
    }

    .grid {
        stroke: var(--ink-faint);
        stroke-opacity: 0.25;
    }

    .diagonal {
        stroke: var(--ink-faint);
        stroke-opacity: 0.5;
        stroke-dasharray: 4 4;
    }

    .curve {
        fill: none;
        stroke: var(--moon);
        stroke-width: 2;
        stroke-linejoin: round;
    }

    /* Same colour as the curve; the dash tells the two apart */
    .unclamped {
        stroke-dasharray: 5 4;
        stroke-opacity: 0.8;
    }

    .marker {
        stroke: var(--calib);
        stroke-opacity: 0.35;
    }

    .live {
        fill: var(--calib);
    }

    .point {
        fill: var(--star-deep);
        cursor: grab;

        &.active {
            cursor: grabbing;
        }

        &:hover,
        &.active {
            fill: color-mix(in oklab, var(--star-deep) 80%, var(--hover-tint));
        }

        &:focus-visible {
            outline: 2px solid var(--moon);
            outline-offset: 2px;
        }

        /* The origin of a symmetric curve does not move, so it does not look grabbable */
        &.fixed {
            fill: var(--ink-faint);
            cursor: default;
        }
    }

    .symmetric {
        display: inline-flex;
        align-items: center;
        gap: var(--s-2);
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }
</style>
