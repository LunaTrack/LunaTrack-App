<script lang="ts">
    import type { Item } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { Badge } from '$lib/ui'

    interface Props {
        item: Item
        /** Some side of the item maps with a graph instead of the simple range. */
        graph: boolean
    }

    let { item, graph }: Props = $props()
</script>

<a class="tile" href="/calibration/{item.id}">
    <span class="label">{layoutLabel(item.label)}</span>

    {#if graph}
        <Badge tone="moon">{m.calib_badge_graph()}</Badge>
    {/if}
</a>

<style>
    .tile {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
        padding: var(--s-4) var(--s-5);
        border-radius: var(--r-control);
        background: var(--twilight);
        color: var(--ink);
        text-decoration: none;
        transition: background-color 120ms var(--ease);

        &:hover {
            background: var(--twilight-hi);
        }
    }

    .label {
        font-family: var(--font-display);
        font-weight: 500;
        letter-spacing: -0.02em;
    }
</style>
