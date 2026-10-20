<script lang="ts">
    import ChevronRight from '@lucide/svelte/icons/chevron-right'
    import type { Item, ItemCalib } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { listText } from '$lib/calibration/list'
    import { getLocale } from '$lib/paraglide/runtime'
    import { m } from '$lib/paraglide/messages'
    import { Badge } from '$lib/ui'
    import { itemIcon } from './icons'

    interface Props {
        item: Item
        /** The calibration of the item, for the status chips; without it there are none. */
        calib?: ItemCalib
    }

    let { item, calib }: Props = $props()

    const Icon = $derived(itemIcon(item.icon))

    const sides = $derived(Object.values(calib?.sides ?? {}))
    const graph = $derived(sides.some(side => side.mode === 'graph'))
    const sync = $derived(Math.round((calib?.lrSync ?? 0) * 100))
    const customFilter = $derived(sides.some(side => Object.values(side.axes).some(axis => axis.filter.mode !== 'inherit')))

    // Messages are not reactive, so this is read while rendering, inside the keyed locale block.
    const meta = $derived(
        [
            item.sides.length > 1
                ? listText(
                      item.sides.map(side => layoutLabel(side.label)),
                      getLocale()
                  )
                : '',
            listText(
                item.axes.map(axis => layoutLabel(axis.label)),
                getLocale()
            )
        ]
            .filter(part => part !== '')
            .join(' · ')
    )
</script>

<a class="tile" href="/calibration/{item.id}">
    <span class="icon" aria-hidden="true"><Icon size="1.4em" /></span>

    <span class="text">
        <span class="label">{layoutLabel(item.label)}</span>
        <span class="meta">{meta}</span>

        {#if graph || sync > 0 || customFilter}
            <span class="chips">
                {#if graph}<Badge tone="moon">{m.calib_badge_graph()}</Badge>{/if}
                {#if sync > 0}<Badge tone="info">{m.calib_badge_sync({ percent: sync })}</Badge>{/if}
                {#if customFilter}<Badge>{m.calib_badge_filter()}</Badge>{/if}
            </span>
        {/if}
    </span>

    <ChevronRight class="go" size="1.2em" aria-hidden="true" />
</a>

<style>
    .tile {
        display: flex;
        align-items: flex-start;
        gap: var(--s-4);
        min-height: 7rem;
        padding: var(--s-4) var(--s-5);
        border-radius: var(--r-control);
        background: var(--twilight);
        color: var(--ink);
        text-decoration: none;
        transition: background-color 150ms var(--ease);

        &:hover {
            background: var(--twilight-hi);
        }

        &:focus-visible {
            outline: 2px solid var(--moon);
            outline-offset: 2px;
        }
    }

    /* A tinted square holds the icon; the moon tone marks it as "where you go" */
    .icon {
        display: grid;
        flex: none;
        place-items: center;
        width: 2.75rem;
        height: 2.75rem;
        border-radius: var(--r-control);
        background: var(--moon-soft);
        color: var(--moon);
        transition: translate 150ms var(--ease);
    }

    .tile:hover .icon {
        translate: 0 -2px;
    }

    .text {
        display: grid;
        flex: 1;
        gap: var(--s-1);
        min-width: 0;
    }

    .label {
        font-family: var(--font-display);
        font-weight: 500;
        letter-spacing: -0.02em;
    }

    .meta {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .chips {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-1) var(--s-2);
        padding-top: var(--s-1);
    }

    .tile :global(.go) {
        align-self: center;
        flex: none;
        color: var(--ink-faint);
        transition:
            translate 150ms var(--ease),
            color 150ms var(--ease);
    }

    .tile:hover :global(.go) {
        translate: 3px 0;
        color: var(--ink);
    }
</style>
