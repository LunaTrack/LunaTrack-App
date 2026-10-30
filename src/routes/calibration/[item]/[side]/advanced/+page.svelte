<script lang="ts">
    import ArrowLeft from '@lucide/svelte/icons/arrow-left'
    import { goto } from '$app/navigation'
    import type { MapMode } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import AxisPanel from '$lib/components/calibration/AxisPanel.svelte'
    import { watchItem } from '$lib/components/calibration/watch.svelte'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Badge, Button, Segmented } from '$lib/ui'
    import type { PageProps } from './$types'

    let { data }: PageProps = $props()

    const item = $derived(calibration.item(data.item))
    const side = $derived(item?.sides.find(s => s.id === data.side))
    const group = $derived(calibration.layout?.groups.find(g => g.items.some(i => i.id === data.item)))
    const sideCalib = $derived(calibration.itemCalib(data.item)?.sides[data.side])

    const itemName = $derived(item ? layoutLabel(item.label) : '')
    const title = $derived(
        item && side
            ? item.sides.length > 1
                ? m.calib_advanced_title({ item: itemName, side: layoutLabel(side.label) })
                : m.calib_advanced_title_single({ item: itemName })
            : ''
    )
    const parent = $derived(item && group ? m.calib_item_title({ group: layoutLabel(group.label), item: itemName }) : '')

    const watch = watchItem(() => (side ? item?.id : undefined))

    // The layout is loaded before this page renders, so a missing item or side is an unknown address
    $effect(() => {
        if (!item || !side) goto(item ? `/calibration/${item.id}` : '/calibration', { replaceState: true })
    })

    let error = $state<string | null>(null)

    async function setMode(mode: string) {
        error = await calibration.edit({ kind: 'mode', item: data.item, side: data.side, mode: mode as MapMode })
    }
</script>

{#if item && side && sideCalib}
    <div class="head">
        <Button variant="quiet" aria-label={m.calib_back_to({ item: parent })} onclick={() => goto(`/calibration/${item.id}`)}>
            {#snippet icon()}<ArrowLeft size="1.2em" aria-hidden="true" />{/snippet}
        </Button>

        <h1>{title}</h1>

        <Badge tone="info">{m.calib_badge_simulated()}</Badge>
    </div>

    {#if watch.error}
        <p class="problem" role="alert">{watch.error}</p>
    {/if}

    <div class="mode">
        <Segmented
            bind:value={() => sideCalib.mode, setMode}
            aria-label={m.calib_mode_label()}
            options={[
                { value: 'simple', label: m.calib_mode_simple() },
                { value: 'graph', label: m.calib_mode_graph() }
            ]}
        />

        {#if error}
            <p class="problem" role="alert">{error}</p>
        {/if}
    </div>

    <div class="axes">
        {#each item.axes as axis (axis.id)}
            {@const params = sideCalib.axes[axis.id]}

            {#if params}
                <AxisPanel item={item.id} side={side.id} {axis} {params} graph={sideCalib.mode === 'graph'} />
            {/if}
        {/each}
    </div>
{/if}

<style>
    .head {
        display: flex;
        align-items: center;
        gap: var(--s-3);

        & h1 {
            font-size: var(--fs-2xl);
        }
    }

    .mode {
        display: flex;
        align-items: center;
        gap: var(--s-4);
    }

    .axes {
        display: grid;
        gap: var(--s-4);
    }

    .problem {
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
