<script lang="ts">
    import { page } from '$app/state'
    import type { Item, ItemCalib } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { settings } from '$lib/state/settings.svelte'
    import { tourTarget } from '$lib/tutorial/targets'

    interface Props {
        item: Item
        /** The calibration of the item, for the L/R chip; without it there is none. */
        calib?: ItemCalib
        /** No model gives any of the item; the row stays clickable, but it is marked. */
        notProvided?: boolean
    }

    let { item, calib, notProvided = false }: Props = $props()

    const selected = $derived(page.params.item === item.id)
    const sync = $derived(Math.round((calib?.lrSync ?? 0) * 100))

    // The chip follows the item's Simple/Advanced switch, not the values: advanced values on a simple item show nothing
    const advanced = $derived(settings.isAdvanced(item.id))
</script>

<a
    href="/calibration/{item.id}"
    class:unprovided={notProvided}
    aria-current={selected ? 'page' : undefined}
    {@attach tourTarget(`item:${item.id}`)}
>
    <span class="label">{layoutLabel(item.label)}</span>

    {#if notProvided || advanced || sync > 0}
        <span class="chips">
            {#if notProvided}<span class="tag">{m.calib_not_provided()}</span>{/if}
            {#if advanced}<span>{m.calib_advanced()}</span>{/if}
            {#if sync > 0}<span class="num">{m.calib_chip_sync({ percent: sync })}</span>{/if}
        </span>
    {/if}
</a>

<style>
    a {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
        min-height: 44px;
        padding: 0 var(--s-3);
        border-radius: var(--r-control);
        color: var(--ink);
        text-decoration: none;
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-mid) var(--ease);

        &:hover {
            background: var(--twilight);
        }

        &:focus-visible {
            outline: 2px solid var(--moon);
            outline-offset: -2px;
        }

        /* The mark behind it slides (`glide`) */
        &[aria-current='page'] {
            background: transparent;
            color: var(--moon);
        }
    }

    /* Dimmed, not disabled: the page still explains why it has no data */
    .unprovided .label {
        color: var(--ink-dim);
    }

    .tag {
        padding: 0 var(--s-1);
        border: 1px solid var(--twilight-hi);
        border-radius: var(--r-control);
        color: var(--ink-dim);
    }

    .label {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    /* Stacked, so a row with both chips still fits the 44 px height */
    .chips {
        display: flex;
        flex: none;
        flex-direction: column;
        align-items: flex-end;
        color: var(--ink-dim);
        font-size: var(--fs-xs);
        line-height: 1.2;
    }
</style>
