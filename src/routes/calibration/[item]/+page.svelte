<script lang="ts">
    import { goto } from '$app/navigation'
    import { layoutLabel } from '$lib/calibration/labels'
    import AdvancedPane from '$lib/components/calibration/AdvancedPane.svelte'
    import ItemActions from '$lib/components/calibration/ItemActions.svelte'
    import SideSection from '$lib/components/calibration/SideSection.svelte'
    import { inactiveAxes, noDataLines, sidesWithoutData, type NoDataLine } from '$lib/components/calibration/live'
    import { watchItem } from '$lib/components/calibration/watch.svelte'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import type { AdvancedSnapshot, CalibrationEdit } from '$lib/api/types'
    import { advancedSnapshot, restoreEdits, simpleEdits } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'
    import { place } from '$lib/state/place.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { noDataReason } from '$lib/state/tracking'
    import { tracking } from '$lib/state/tracking.svelte'
    import { Badge, Button, Dialog, Segmented } from '$lib/ui'
    import type { PageProps } from './$types'

    let { data }: PageProps = $props()

    const item = $derived(calibration.item(data.item))

    // An item without an advanced view stays simple, whatever an old setting says
    const mode = $derived(item?.advanced && settings.isAdvanced(data.item) ? 'advanced' : 'simple')

    // One watch for both modes, so the live values keep moving whichever pane is showing
    const watch = watchItem(() => item?.id)

    // Each side without data, with why the tracking state says it has none; the reason is null until that state is known
    const noData = $derived(
        item
            ? noDataLines(
                  sidesWithoutData(calibration.live, item.id).map(side => ({
                      side,
                      reason: noDataReason(tracking.state, item.id, side, inactiveAxes(calibration.live, item.id, side))
                  })),
                  item.sides.length
              )
            : []
    )

    /** The wording of one no-data note. A null reason keeps the general wording of before. */
    function noDataText(line: NoDataLine): string {
        const sideName =
            line.side === null || !item ? null : layoutLabel(item.sides.find(side => side.id === line.side)?.label ?? '')

        switch (line.reason) {
            case 'notProvided':
                return sideName === null ? m.calib_no_data_not_provided() : m.calib_no_data_not_provided_side({ side: sideName })
            case 'noModel':
                return sideName === null ? m.calib_no_data_no_model() : m.calib_no_data_no_model_side({ side: sideName })
            case 'notRunning':
                return sideName === null ? m.calib_no_data_not_running() : m.calib_no_data_not_running_side({ side: sideName })
            case 'paused':
                return sideName === null ? m.calib_no_data_paused() : m.calib_no_data_paused_side({ side: sideName })
            case 'camera':
                return sideName === null ? m.calib_no_data_camera() : m.calib_no_data_camera_side({ side: sideName })
            default:
                return sideName === null ? m.calib_no_data() : m.calib_no_data_side({ side: sideName })
        }
    }

    // The layout is loaded before this page renders, so a missing item is an unknown id
    $effect(() => {
        if (item) place.item = item.id
        else goto('/calibration', { replaceState: true })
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
    <!-- Keyed by item: the route reuses the page across items, but its scroll position, sides and job state belong to one -->
    {#key item.id}
        <div class="page arrive">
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
                <p class="problem" role="alert" transition:reveal>{watch.error}</p>
            {/if}

            {#each noData as line (`${line.reason}:${line.side}`)}
                <p class="note" role="status" transition:reveal>{noDataText(line)}</p>
            {/each}

            {#if item.id === 'eyelid' && tracking.state?.eyelidReset}
                <p class="note" role="status" transition:reveal>{m.track_eyelid_reset()}</p>
            {/if}

            {#if item.id === 'gaze' && tracking.state?.gazeReset}
                <p class="note" role="status" transition:reveal>{m.track_gaze_reset()}</p>
            {/if}

            <ItemActions bind:this={actions} {item} simple={mode === 'simple'} />

            {#if mode === 'advanced'}
                <AdvancedPane {item} onEdit={() => actions?.clearResult()} />
            {:else}
                {#each item.sides as side (side.id)}
                    <SideSection {item} {side} header={item.sides.length > 1} onEdit={() => actions?.clearResult()} />
                {/each}
            {/if}
        </div>
    {/key}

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
