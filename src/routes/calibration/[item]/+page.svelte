<script lang="ts">
    import { goto } from '$app/navigation'
    import { layoutLabel } from '$lib/calibration/labels'
    import AdvancedPane from '$lib/components/calibration/AdvancedPane.svelte'
    import ItemActions from '$lib/components/calibration/ItemActions.svelte'
    import SideSection from '$lib/components/calibration/SideSection.svelte'
    import { sidesWithoutData } from '$lib/components/calibration/live'
    import { watchItem } from '$lib/components/calibration/watch.svelte'
    import { m } from '$lib/paraglide/messages'
    import type { AdvancedSnapshot, CalibrationEdit } from '$lib/api/types'
    import { advancedSnapshot, restoreEdits, simpleEdits } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { Badge, Button, Dialog, Segmented } from '$lib/ui'
    import type { PageProps } from './$types'

    let { data }: PageProps = $props()

    const item = $derived(calibration.item(data.item))

    // An item without an advanced view stays simple, whatever an old setting says
    const mode = $derived(item?.advanced && settings.isAdvanced(data.item) ? 'advanced' : 'simple')

    // One watch for both modes, so the live values keep moving whichever pane is showing
    const watch = watchItem(() => item?.id)

    const noData = $derived(item?.sides.filter(side => sidesWithoutData(calibration.live, item.id).includes(side.id)) ?? [])

    // The layout is loaded before this page renders, so a missing item is an unknown id
    $effect(() => {
        if (!item) goto('/calibration', { replaceState: true })
    })

    let actions = $state<ItemActions>()
    let confirming = $state(false)
    let switching = $state(false)

    // The switch is the app's memory of the item's mode, which the list shows as the Advanced chip
    async function remember(advanced: boolean, snapshot?: AdvancedSnapshot) {
        const error = await settings.setAdvanced(data.item, advanced, snapshot)

        if (error !== null) toasts.error(error)
    }

    /** Send edits in order, stopping at the first failure, after which the item stays in the mode it was in. */
    async function send(edits: CalibrationEdit[]): Promise<boolean> {
        for (const edit of edits) {
            const error = await calibration.edit(edit)

            if (error !== null) {
                toasts.error(error)

                return false
            }
        }

        return true
    }

    // Coming back finds what Advanced held. Simple mode holds nothing it does not show, so leaving asks first.
    async function setMode(next: string) {
        if (!item) return

        const calib = calibration.itemCalib(item.id)

        if (next === 'advanced') {
            actions?.clearResult()

            if (await send(restoreEdits(item, calib, settings.value.advancedSnapshots[item.id]))) await remember(true)
        } else if (simpleEdits(item, calib).length > 0) {
            confirming = true
        } else {
            await remember(false)
        }
    }

    async function backToSimple() {
        if (!item) return

        const calib = calibration.itemCalib(item.id)
        const snapshot = advancedSnapshot(item, calib)

        switching = true
        actions?.clearResult()

        const sent = await send(simpleEdits(item, calib))

        switching = false
        confirming = false

        if (sent) await remember(false, snapshot)
    }
</script>

{#if item}
    <div class="page">
        <div class="head">
            <h1>{layoutLabel(item.label)}</h1>

            {#if calibration.live?.inputSource === 'simulated'}
                <Badge tone="info">{m.calib_badge_simulated()}</Badge>
            {/if}

            {#if item.advanced}
                <div class="switch">
                    <Segmented
                        bind:value={() => mode, setMode}
                        aria-label={m.calib_editing_mode()}
                        options={[
                            { value: 'simple', label: m.calib_mode_simple() },
                            { value: 'advanced', label: m.calib_advanced() }
                        ]}
                    />
                </div>
            {/if}
        </div>

        {#if watch.error}
            <p class="problem" role="alert">{watch.error}</p>
        {/if}

        {#if noData.length > 0 && noData.length === item.sides.length}
            <p class="note" role="status">{m.calib_no_data()}</p>
        {:else}
            {#each noData as side (side.id)}
                <p class="note" role="status">{m.calib_no_data_side({ side: layoutLabel(side.label) })}</p>
            {/each}
        {/if}

        <!-- Keyed by item: the panes are reused across items by the route, but their side and job state is not -->
        {#key item.id}
            <ItemActions bind:this={actions} {item} simple={mode === 'simple'} />

            {#if mode === 'advanced'}
                <AdvancedPane {item} onEdit={() => actions?.clearResult()} />
            {:else}
                {#each item.sides as side (side.id)}
                    <SideSection {item} {side} header={item.sides.length > 1} onEdit={() => actions?.clearResult()} />
                {/each}
            {/if}
        {/key}
    </div>

    <Dialog bind:open={confirming} title={m.calib_to_simple_title()}>
        <p>{m.calib_to_simple_body({ item: layoutLabel(item.label) })}</p>

        {#snippet actions()}
            <Button disabled={switching} onclick={() => (confirming = false)}>{m.common_cancel()}</Button>
            <Button variant="primary" busy={switching} onclick={backToSimple}>{m.calib_to_simple_confirm()}</Button>
        {/snippet}
    </Dialog>
{/if}

<style>
    /* Scrolls by itself, so the list and the title strip stay where they are */
    .page {
        display: flex;
        flex-direction: column;
        gap: var(--s-4);
        height: 100%;
        padding: var(--s-5) var(--s-6);
        overflow-y: auto;
    }

    .head {
        display: flex;
        flex: none;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-3);

        & h1 {
            font-size: var(--fs-2xl);
        }
    }

    .switch {
        margin-left: auto;
    }

    .note {
        color: var(--ink-dim);
    }

    .problem {
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
