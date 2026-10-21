<script lang="ts">
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import type { Axis, AxisParams, CalibrationEdit, FilterSettings, Point } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { defaultAxisParams } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Collapsible, ConfirmButton, Panel } from '$lib/ui'
    import CopyPaste from './CopyPaste.svelte'
    import CurveEditor from './CurveEditor.svelte'
    import FilterControls from './FilterControls.svelte'
    import { liveAxis } from './live'
    import RangeBar from './RangeBar.svelte'
    import RangeChip from './RangeChip.svelte'

    interface Props {
        item: string
        side: string
        axis: Axis
        /** The calibration of this axis. */
        params: AxisParams
        /** The side maps with a graph: the sensitivity range gives way to the curve editor. */
        graph: boolean
        /** Called when the user changes something, so the page can drop a stale undo offer. */
        onEdit?: () => void
    }

    let { item, side, axis, params, graph, onEdit }: Props = $props()

    // Every section starts open; the panel is where the user came to tune things.
    let open = $state({ filter: true, sensitivity: true, clamp: true })
    let error = $state<string | null>(null)

    const name = $derived(layoutLabel(axis.label))

    // What a section reset goes back to: the identity calibration of this axis.
    const defaults = $derived(defaultAxisParams(axis.domain))
    const live = $derived(liveAxis(calibration.live, item, side, axis.id))
    const liveBar = $derived(live ? { filtered: live.filtered, final: live.final } : null)

    /** The edit that sends the whole axis with one field replaced. */
    function patchEdit(patch: Partial<AxisParams>): CalibrationEdit {
        return { kind: 'axis', item, side, axis: axis.id, params: { ...params, ...patch } }
    }

    // Each step of a drag is shown and previewed; the last one is saved
    function preview(patch: Partial<AxisParams>) {
        onEdit?.()
        calibration.preview(patchEdit(patch), message => (error = message))
    }

    async function change(patch: Partial<AxisParams>) {
        onEdit?.()
        error = await calibration.edit(patchEdit(patch))
    }

    async function reset() {
        onEdit?.()
        error = await calibration.edit({ kind: 'resetAxis', item, side, axis: axis.id })
    }
</script>

{#snippet filtering()}
    <Collapsible bind:open={open.filter}>
        {#snippet title()}{m.calib_filtering()}{/snippet}

        <FilterControls
            id="{item}:{side}:{axis.id}"
            value={params.filter}
            allowInherit
            inherited={calibration.calibration?.global.filterDefaults}
            onChange={(filter: FilterSettings) => change({ filter })}
            onPreview={(filter: FilterSettings) => preview({ filter })}
        />
    </Collapsible>
{/snippet}

{#snippet clamping()}
    <Collapsible bind:open={open.clamp}>
        {#snippet title()}{m.calib_clamp()}{/snippet}
        {#snippet aside()}
            <span class="aside">
                <RangeChip
                    value={params.clamp}
                    domain={axis.domain}
                    label={m.calib_clamp_label({ axis: name })}
                    onCommit={clamp => change({ clamp })}
                />

                <CopyPaste
                    kind="range"
                    domain={axis.domain}
                    label={m.calib_clamp()}
                    value={params.clamp}
                    onPaste={clamp => change({ clamp })}
                />

                <ConfirmButton
                    compact
                    label={m.calib_reset_clamp()}
                    confirmLabel={m.calib_reset_confirm()}
                    onConfirm={() => change({ clamp: defaults.clamp })}
                >
                    {#snippet icon()}<RotateCcw size="1em" aria-hidden="true" />{/snippet}
                </ConfirmButton>
            </span>
        {/snippet}

        <RangeBar
            domain={axis.domain}
            range={params.clamp}
            clamp={params.clamp}
            live={liveBar}
            label={m.calib_clamp_label({ axis: name })}
            onInput={clamp => preview({ clamp })}
            onCommit={clamp => change({ clamp })}
        />
    </Collapsible>
{/snippet}

<Panel>
    {#snippet heading()}{name}{/snippet}

    {#snippet aside()}
        <ConfirmButton compact label={m.calib_reset()} confirmLabel={m.calib_reset_confirm()} onConfirm={reset}>
            {#snippet icon()}<RotateCcw size="1em" aria-hidden="true" />{/snippet}
        </ConfirmButton>
    {/snippet}

    <div class="body" class:graph>
        <div class="controls">
            {@render filtering()}

            {#if !graph}
                <Collapsible bind:open={open.sensitivity}>
                    {#snippet title()}{m.calib_sensitivity()}{/snippet}
                    {#snippet aside()}
                        <span class="aside">
                            <RangeChip
                                value={params.range}
                                domain={axis.domain}
                                label={m.calib_range_label({ axis: name })}
                                onCommit={range => change({ range })}
                            />

                            <CopyPaste
                                kind="range"
                                domain={axis.domain}
                                label={m.calib_sensitivity()}
                                value={params.range}
                                onPaste={range => change({ range })}
                            />

                            <ConfirmButton
                                compact
                                label={m.calib_reset_sensitivity()}
                                confirmLabel={m.calib_reset_confirm()}
                                onConfirm={() => change({ range: defaults.range })}
                            >
                                {#snippet icon()}<RotateCcw size="1em" aria-hidden="true" />{/snippet}
                            </ConfirmButton>
                        </span>
                    {/snippet}

                    <RangeBar
                        domain={axis.domain}
                        range={params.range}
                        clamp={params.clamp}
                        live={liveBar}
                        label={m.calib_range_label({ axis: name })}
                        onInput={range => preview({ range })}
                        onCommit={range => change({ range })}
                    />
                </Collapsible>
            {/if}

            {@render clamping()}
        </div>

        {#if graph}
            <div class="curve">
                <h3>{m.calib_graph_heading()}</h3>

                <CurveEditor
                    domain={axis.domain}
                    points={params.curve}
                    live={live ? { x: live.centered, y: live.clamped } : null}
                    onInput={(curve: Point[]) => preview({ curve })}
                    onCommit={(curve: Point[]) => change({ curve })}
                    clamp={params.clamp}
                    symmetric={params.symmetric}
                    onSymmetricChange={(symmetric: boolean, curve: Point[]) => change({ symmetric, curve })}
                />
            </div>
        {/if}
    </div>

    {#if error}
        <p class="error" role="alert">{error}</p>
    {/if}
</Panel>

<style>
    /* The range and its reset sit together at the end of the section heading */
    .aside {
        display: inline-flex;
        align-items: center;
        gap: var(--s-1);
    }

    .body {
        display: grid;
        gap: var(--s-5);

        &.graph {
            grid-template-columns: minmax(0, 1fr) minmax(16rem, 1fr);
            align-items: start;
        }
    }

    .controls {
        display: grid;
        gap: var(--s-4);
    }

    .curve {
        display: grid;
        gap: var(--s-2);

        & h3 {
            color: var(--ink-dim);
            font-family: var(--font-body);
            font-size: var(--fs-sm);
            font-weight: 400;
            letter-spacing: 0;
        }
    }

    .error {
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
