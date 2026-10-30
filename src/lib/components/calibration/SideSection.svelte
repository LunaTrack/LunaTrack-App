<script lang="ts">
    import ChevronRight from '@lucide/svelte/icons/chevron-right'
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import Settings2 from '@lucide/svelte/icons/settings-2'
    import { Collapsible } from 'bits-ui'
    import { goto } from '$app/navigation'
    import type { Axis, Item, Side } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import type { CalibrationEdit } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Badge, Button, ConfirmButton } from '$lib/ui'
    import { liveAxis } from './live'
    import RangeBar from './RangeBar.svelte'
    import CopyPaste from './CopyPaste.svelte'
    import RangeChip from './RangeChip.svelte'

    interface Props {
        item: Item
        side: Side
        /** Show the collapsible side header; single-side items show the axis rows only. */
        header: boolean
        /** Called when the user changes something, so the page can drop a stale undo offer. */
        onEdit?: () => void
    }

    let { item, side, header, onEdit }: Props = $props()

    let open = $state(true)
    let error = $state<string | null>(null)

    const graph = $derived(calibration.itemCalib(item.id)?.sides[side.id]?.mode === 'graph')

    /** The edit that sets the range of one axis, or undefined while the calibration is not there. */
    function rangeEdit(axis: Axis, range: [number, number]): CalibrationEdit | undefined {
        const params = calibration.axisParams(item.id, side.id, axis.id)

        return params && { kind: 'axis', item: item.id, side: side.id, axis: axis.id, params: { ...params, range } }
    }

    // Each step of a drag is shown and previewed; the last one is saved
    function previewRange(axis: Axis, range: [number, number]) {
        const edit = rangeEdit(axis, range)
        if (!edit) return

        onEdit?.()
        calibration.preview(edit, message => (error = message))
    }

    async function setRange(axis: Axis, range: [number, number]) {
        const edit = rangeEdit(axis, range)
        if (!edit) return

        onEdit?.()
        error = await calibration.edit(edit)
    }

    async function resetAxis(axis: Axis) {
        onEdit?.()
        error = await calibration.edit({ kind: 'resetAxis', item: item.id, side: side.id, axis: axis.id })
    }
</script>

{#snippet rows()}
    <div class="rows">
        {#each item.axes as axis (axis.id)}
            {@const params = calibration.axisParams(item.id, side.id, axis.id)}
            {@const live = liveAxis(calibration.live, item.id, side.id, axis.id)}

            <div class="row">
                <span class="name">
                    <span class="axis">{layoutLabel(axis.label)}</span>

                    <!-- The range follows the handles while they are dragged; in graph mode the curve replaces it -->
                    {#if !graph && params}
                        <RangeChip
                            value={params.range}
                            domain={axis.domain}
                            label={m.calib_range_label({ axis: layoutLabel(axis.label) })}
                            onCommit={range => setRange(axis, range)}
                        />
                    {/if}
                </span>

                <span class="separator" aria-hidden="true"></span>

                <div class="bar">
                    <RangeBar
                        domain={axis.domain}
                        range={graph ? undefined : params?.range}
                        clamp={params?.clamp}
                        live={live ? { filtered: live.filtered, final: live.final } : null}
                        label={m.calib_range_label({ axis: layoutLabel(axis.label) })}
                        onInput={range => previewRange(axis, range)}
                        onCommit={range => setRange(axis, range)}
                    />

                    {#if graph}
                        <Badge tone="moon">{m.calib_badge_graph()}</Badge>
                    {/if}
                </div>

                <span class="reset">
                    {#if !graph && params}
                        <CopyPaste
                            kind="range"
                            domain={axis.domain}
                            label={m.calib_sensitivity()}
                            value={params.range}
                            onPaste={range => setRange(axis, range)}
                        />
                    {/if}

                    <ConfirmButton
                        compact
                        label={m.calib_reset()}
                        confirmLabel={m.calib_reset_confirm()}
                        onConfirm={() => resetAxis(axis)}
                    >
                        {#snippet icon()}<RotateCcw size="1em" aria-hidden="true" />{/snippet}
                    </ConfirmButton>
                </span>
            </div>
        {/each}

        {#if error}
            <p class="error" role="alert">{error}</p>
        {/if}
    </div>
{/snippet}

{#if header}
    <Collapsible.Root bind:open>
        <div class="head">
            <Collapsible.Trigger class="side-trigger">
                <ChevronRight size="1em" class="chevron" aria-hidden="true" />
                {layoutLabel(side.label)}
            </Collapsible.Trigger>

            {#if item.advanced}
                <Button size="sm" variant="secondary" onclick={() => goto(`/calibration/${item.id}/${side.id}/advanced`)}>
                    {#snippet icon()}<Settings2 size="1em" aria-hidden="true" />{/snippet}
                    {m.calib_advanced()}
                </Button>
            {/if}
        </div>

        <Collapsible.Content class="side-content">
            {@render rows()}
        </Collapsible.Content>
    </Collapsible.Root>
{:else}
    {@render rows()}
{/if}

<style>
    .head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
    }

    /* Same look as the shared Collapsible, but the header also holds a button, which a trigger cannot contain */
    :global(.side-trigger) {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        padding: var(--s-1) 0;
        border: 0;
        background: transparent;
        color: var(--ink);
        font-family: var(--font-display);
        font-weight: 500;

        &:hover {
            color: var(--moon);
        }

        & :global(.chevron) {
            color: var(--ink-dim);
            transition: rotate 120ms var(--ease);
        }

        &[data-state='open'] :global(.chevron) {
            rotate: 90deg;
        }
    }

    :global(.side-content) {
        padding-top: var(--s-2);
    }

    .rows {
        display: grid;
        gap: var(--s-3);
    }

    /* The bar is taller than its track (handles and bubbles stand above it), so the name, separator and reset
       are boxes as tall as the track at the bottom of the row: their centres line up with the track's */
    .row {
        --track: 1.1rem;

        display: grid;
        grid-template-columns: 13rem auto minmax(0, 1fr) auto;
        align-items: end;
        gap: var(--s-4);
    }

    .separator {
        width: 1px;
        height: var(--track);
        background: var(--ink-faint);
        opacity: 0.5;
    }

    .reset {
        display: flex;
        align-items: center;
        height: var(--track);
    }

    /* The range sits at the end of the name column, so it lines up from row to row */
    .name {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-2);
        height: var(--track);
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .axis {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .bar {
        display: flex;
        align-items: flex-end;
        gap: var(--s-3);

        & :global(.rangebar) {
            flex: 1;
            min-width: 0;
        }
    }

    .error {
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
