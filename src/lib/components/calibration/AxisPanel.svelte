<script lang="ts">
    import type { Axis, AxisParams, FilterSettings, Point } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Collapsible, Panel } from '$lib/ui'
    import CurveEditor from './CurveEditor.svelte'
    import FilterControls from './FilterControls.svelte'
    import { liveAxis } from './live'
    import RangeBar from './RangeBar.svelte'

    interface Props {
        item: string
        side: string
        axis: Axis
        /** The calibration of this axis. */
        params: AxisParams
        /** The side maps with a graph: the ease range gives way to the curve editor. */
        graph: boolean
        /** Called when the user changes something, so the page can drop a stale undo offer. */
        onEdit?: () => void
    }

    let { item, side, axis, params, graph, onEdit }: Props = $props()

    // Every section starts open; the panel is where the user came to tune things.
    let open = $state({ filter: true, ease: true, clamp: true })
    let error = $state<string | null>(null)

    const name = $derived(layoutLabel(axis.label))
    const live = $derived(liveAxis(calibration.live, item, side, axis.id))
    const liveBar = $derived(live ? { filtered: live.filtered, final: live.final } : null)

    /** Send the whole axis with one field replaced. */
    async function change(patch: Partial<AxisParams>) {
        onEdit?.()
        error = await calibration.edit({ kind: 'axis', item, side, axis: axis.id, params: { ...params, ...patch } })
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
        />
    </Collapsible>
{/snippet}

{#snippet clamping()}
    <Collapsible bind:open={open.clamp}>
        {#snippet title()}{m.calib_clamp()}{/snippet}

        <RangeBar
            domain={axis.domain}
            range={params.clamp}
            live={liveBar}
            label={m.calib_clamp_label({ axis: name })}
            onCommit={clamp => change({ clamp })}
        />
    </Collapsible>
{/snippet}

<Panel>
    {#snippet heading()}{name}{/snippet}

    <div class="body" class:graph>
        <div class="controls">
            {@render filtering()}

            {#if !graph}
                <Collapsible bind:open={open.ease}>
                    {#snippet title()}{m.calib_ease_range()}{/snippet}

                    <RangeBar
                        domain={axis.domain}
                        range={params.range}
                        live={liveBar}
                        label={m.calib_range_label({ axis: name })}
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
                    live={live ? { x: live.centered, y: live.value } : null}
                    onCommit={(curve: Point[]) => change({ curve })}
                />
            </div>
        {/if}
    </div>

    {#if error}
        <p class="error" role="alert">{error}</p>
    {/if}
</Panel>

<style>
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
