<script lang="ts">
    import type { Axis, AxisParams, CalibrationEdit, FilterSettings, Point } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { defaultAxisParams } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Separator } from '$lib/ui'
    import CopyPaste from './CopyPaste.svelte'
    import CurveEditor from './CurveEditor.svelte'
    import FilterControls from './FilterControls.svelte'
    import { liveAxis } from './live'
    import RangeBar from './RangeBar.svelte'
    import RangeChip from './RangeChip.svelte'
    import ResetButton from './ResetButton.svelte'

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

    let error = $state<string | null>(null)

    const name = $derived(layoutLabel(axis.label))

    // What a section reset goes back to: the identity calibration of this axis.
    const defaults = $derived(defaultAxisParams(axis.domain))
    const live = $derived(liveAxis(calibration.live, item, side, axis.id))
    const liveBar = $derived(live ? { raw: live.raw, final: live.final } : null)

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

<section class="axis">
    <div class="row">
        <h3>{name}</h3>

        <ResetButton
            label={m.calib_reset_axis({ axis: name })}
            question={m.calib_reset_axis_confirm({ axis: name })}
            onConfirm={reset}
        />
    </div>

    <div class="sections" class:graph>
        <div class="section filter">
            <FilterControls
                id="{item}:{side}:{axis.id}"
                value={params.filter}
                allowInherit
                inherited={calibration.calibration?.global.filterDefaults}
                fast={axis.fastFilter ?? false}
                onChange={(filter: FilterSettings) => change({ filter })}
                onPreview={(filter: FilterSettings) => preview({ filter })}
            />
        </div>

        <div class="rule upright"><Separator /></div>

        <div class="section curve">
            {#if graph}
                <h4>{m.calib_sensitivity()}</h4>

                <CurveEditor
                    domain={axis.domain}
                    points={params.curve}
                    live={live
                        ? { x: live.centered, y: Math.min(params.clamp[1], Math.max(params.clamp[0], live.mapped)) }
                        : null}
                    onInput={(curve: Point[]) => preview({ curve })}
                    onCommit={(curve: Point[]) => change({ curve })}
                    clamp={params.clamp}
                    symmetric={params.symmetric}
                    onSymmetricChange={(symmetric: boolean, curve: Point[]) => change({ symmetric, curve })}
                />
            {:else}
                <div class="row">
                    <h4>{m.calib_sensitivity()}</h4>

                    <RangeChip
                        value={params.range}
                        domain={axis.domain}
                        label={m.calib_range_label({ axis: name })}
                        onCommit={range => change({ range })}
                    />

                    <span class="tools">
                        <CopyPaste
                            kind="range"
                            domain={axis.domain}
                            label={m.calib_sensitivity()}
                            value={params.range}
                            onPaste={range => change({ range })}
                        />

                        <ResetButton
                            label={m.calib_reset_sensitivity()}
                            question={m.calib_reset_sensitivity_confirm()}
                            onConfirm={() => change({ range: defaults.range })}
                        />
                    </span>
                </div>

                <RangeBar
                    domain={axis.domain}
                    range={params.range}
                    clamp={params.clamp}
                    live={liveBar}
                    label={m.calib_range_label({ axis: name })}
                    onInput={range => preview({ range })}
                    onCommit={range => change({ range })}
                />
            {/if}
        </div>

        <div class="rule across"><Separator /></div>

        <div class="section clamp">
            <div class="row">
                <h4>{m.calib_clamp()}</h4>

                <RangeChip
                    value={params.clamp}
                    domain={axis.domain}
                    label={m.calib_clamp_label({ axis: name })}
                    onCommit={clamp => change({ clamp })}
                />

                <span class="tools">
                    <CopyPaste
                        kind="range"
                        domain={axis.domain}
                        label={m.calib_clamp()}
                        value={params.clamp}
                        onPaste={clamp => change({ clamp })}
                    />

                    <ResetButton
                        label={m.calib_reset_clamp()}
                        question={m.calib_reset_clamp_confirm()}
                        onConfirm={() => change({ clamp: defaults.clamp })}
                    />
                </span>
            </div>

            <RangeBar
                domain={axis.domain}
                range={params.clamp}
                clamp={params.clamp}
                live={liveBar}
                label={m.calib_clamp_label({ axis: name })}
                onInput={clamp => preview({ clamp })}
                onCommit={clamp => change({ clamp })}
            />
        </div>
    </div>

    {#if error}
        <p class="error" role="alert">{error}</p>
    {/if}
</section>

<style>
    .axis {
        container-type: inline-size;
        display: grid;
        align-content: start;
        gap: var(--s-3);
        min-width: 0;
    }

    .sections,
    .section {
        display: grid;
        align-content: start;
        gap: var(--s-3);
        min-width: 0;
    }

    /* The curve and the range take each other's place */
    .curve > :global(*) {
        animation: lt-fade var(--t-mid) var(--ease);
    }

    /* With room to spare the other controls move beside the curve. It grows first, then they take what is left.
       A range needs none of this: it is a bar, which simply grows with the width */
    @container (min-width: 44rem) {
        .graph {
            grid-template-columns: minmax(0, 28rem) 1px minmax(22rem, 1fr);
            grid-template-rows: auto auto 1fr;
            grid-template-areas:
                'curve upright filter'
                'curve upright across'
                'curve upright clamp';
            column-gap: var(--s-5);
        }

        .graph > .filter {
            grid-area: filter;
        }

        .graph > .curve {
            grid-area: curve;
        }

        .graph > .clamp {
            grid-area: clamp;
        }

        .graph > .across {
            grid-area: across;
        }

        .graph > .upright {
            grid-area: upright;
            background: var(--twilight-hi);

            & > :global(*) {
                display: none;
            }
        }
    }

    /* A heading, what belongs to it, and its tools at the row's right end */
    .row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-2);
    }

    h3 {
        color: var(--moon);
        font-size: var(--fs-md);
    }

    h4 {
        color: var(--ink-dim);
        font-family: var(--font-body);
        font-size: var(--fs-sm);
        font-weight: 500;
    }

    .tools {
        display: inline-flex;
        align-items: center;
        gap: var(--s-1);
        margin-left: auto;
    }

    .error {
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
