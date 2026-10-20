<script lang="ts">
    import ChevronRight from '@lucide/svelte/icons/chevron-right'
    import { Collapsible } from 'bits-ui'
    import { goto } from '$app/navigation'
    import type { Axis, Item, Side } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Badge, Button } from '$lib/ui'
    import { liveAxis } from './live'
    import RangeBar from './RangeBar.svelte'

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

    async function setRange(axis: Axis, range: [number, number]) {
        const params = calibration.axisParams(item.id, side.id, axis.id)
        if (!params) return

        onEdit?.()
        error = await calibration.edit({
            kind: 'axis',
            item: item.id,
            side: side.id,
            axis: axis.id,
            params: { ...params, range }
        })
    }
</script>

{#snippet rows()}
    <div class="rows">
        {#each item.axes as axis (axis.id)}
            {@const params = calibration.axisParams(item.id, side.id, axis.id)}
            {@const live = liveAxis(calibration.live, item.id, side.id, axis.id)}

            <div class="row">
                <span class="name">{layoutLabel(axis.label)}</span>

                <div class="bar">
                    <RangeBar
                        domain={axis.domain}
                        range={graph ? undefined : params?.range}
                        live={live ? { filtered: live.filtered, final: live.final } : null}
                        label={m.calib_range_label({ axis: layoutLabel(axis.label) })}
                        onCommit={range => setRange(axis, range)}
                    />

                    {#if graph}
                        <Badge tone="moon">{m.calib_badge_graph()}</Badge>
                    {/if}
                </div>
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
                <Button size="sm" variant="quiet" onclick={() => goto(`/calibration/${item.id}/${side.id}/advanced`)}>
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

    .row {
        display: grid;
        grid-template-columns: 9rem minmax(0, 1fr);
        align-items: end;
        gap: var(--s-4);
    }

    .name {
        padding-bottom: 0.1rem;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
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
