<script lang="ts">
    import type { Item, MapMode } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { Panel, Segmented } from '$lib/ui'
    import AxisPanel from './AxisPanel.svelte'

    interface Props {
        item: Item
        /** Called when the user changes something, so the page can drop a stale undo offer. */
        onEdit?: () => void
    }

    let { item, onEdit }: Props = $props()

    const itemCalib = $derived(calibration.itemCalib(item.id))

    async function setMode(side: string, mode: string) {
        onEdit?.()

        const error = await calibration.edit({ kind: 'mode', item: item.id, side, mode: mode as MapMode })
        if (error) toasts.error(error)
    }
</script>

<!-- One panel per side, in the order Simple mode shows them, so switching modes keeps the page's shape -->
{#each item.sides as side (side.id)}
    {@const sideCalib = itemCalib?.sides[side.id]}

    {#if sideCalib}
        <Panel>
            {#snippet heading()}
                {item.sides.length > 1 ? layoutLabel(side.label) : m.calib_side_settings()}
            {/snippet}

            {#snippet aside()}
                <span class="mode">
                    <span class="mode-label">{m.calib_mode_title()}</span>

                    <Segmented
                        bind:value={() => sideCalib.mode, mode => setMode(side.id, mode)}
                        aria-label={m.calib_mode_title()}
                        options={[
                            { value: 'simple', label: m.calib_mode_range() },
                            { value: 'graph', label: m.calib_mode_graph() }
                        ]}
                    />
                </span>
            {/snippet}

            <div class="room">
                <div class="axes">
                    {#each item.axes as axis, index (axis.id)}
                        {@const params = sideCalib.axes[axis.id]}

                        {#if index > 0}
                            <div class="line"></div>
                        {/if}

                        {#if params}
                            <div class="axis">
                                <AxisPanel
                                    item={item.id}
                                    side={side.id}
                                    {axis}
                                    {params}
                                    graph={sideCalib.mode === 'graph'}
                                    {onEdit}
                                />
                            </div>
                        {/if}
                    {/each}
                </div>
            </div>
        </Panel>
    {/if}
{/each}

<style>
    .mode {
        display: flex;
        align-items: center;
        gap: var(--s-3);
    }

    .mode-label {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    /* The pane's width is the user's as much as the window's, so the layout answers to the room it really has */
    .room {
        container-type: inline-size;
    }

    /* The axes of a side stand next to each other at equal widths, however many it has */
    .axes {
        display: flex;
        gap: var(--s-5);
    }

    .axis {
        flex: 1 1 0;
        min-width: 0;
    }

    .line {
        flex: none;
        width: 1px;
        background: var(--twilight-hi);
    }

    /* Two axes this narrow would squeeze their controls, so each takes the whole width */
    @container (max-width: 40rem) {
        .axes {
            flex-direction: column;
        }

        .axis {
            flex: none;
        }

        .line {
            width: auto;
            height: 1px;
        }
    }
</style>
