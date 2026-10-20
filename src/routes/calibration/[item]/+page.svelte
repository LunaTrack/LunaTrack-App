<script lang="ts">
    import ArrowLeft from '@lucide/svelte/icons/arrow-left'
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import Settings2 from '@lucide/svelte/icons/settings-2'
    import { goto } from '$app/navigation'
    import type { Action, JobKind } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import GazeView from '$lib/components/calibration/GazeView.svelte'
    import RecenterButton from '$lib/components/calibration/RecenterButton.svelte'
    import SideSection from '$lib/components/calibration/SideSection.svelte'
    import { watchItem } from '$lib/components/calibration/watch.svelte'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { actionKey } from '$lib/state/calibration'
    import { Badge, Button, Slider } from '$lib/ui'
    import type { PageProps } from './$types'

    let { data }: PageProps = $props()

    const item = $derived(calibration.item(data.item))
    const group = $derived(calibration.layout?.groups.find(g => g.items.some(i => i.id === data.item)))
    const title = $derived(
        item && group ? m.calib_item_title({ group: layoutLabel(group.label), item: layoutLabel(item.label) }) : ''
    )
    const itemCalib = $derived(calibration.itemCalib(data.item))

    const watch = watchItem(() => item?.id)

    // The layout is loaded before this page renders, so a missing item is an unknown id
    $effect(() => {
        if (!item) goto('/calibration', { replaceState: true })
    })

    // What the last job did, kept after the snapshot stops carrying it, until the user changes something.
    let lastJob = $state<{ kind: JobKind; ok: boolean; message: string | null } | null>(null)
    let seen = false

    $effect(() => {
        const result = calibration.jobResult

        if (!result) {
            seen = false

            return
        }
        if (seen) return

        seen = true
        lastJob = result
    })

    let error = $state<string | null>(null)

    // What the L/R sync slider shows while it is dragged
    let syncDragged = $state<number | null>(null)

    const sync = $derived(Math.round((itemCalib?.lrSync ?? 0) * 100))

    const busy = $derived(calibration.job !== null)

    function clearResult() {
        lastJob = null
    }

    // Each step of the drag is shown and previewed; the last one is saved
    function dragSync(percent: number) {
        syncDragged = percent
        clearResult()
        calibration.preview({ kind: 'lrSync', item: data.item, value: percent / 100 }, message => (error = message))
    }

    async function resetCenter() {
        clearResult()
        error = await calibration.edit({ kind: 'resetCenter', item: data.item })
    }

    async function commitSync(percent: number) {
        syncDragged = null
        clearResult()
        error = await calibration.edit({ kind: 'lrSync', item: data.item, value: percent / 100 })
    }

    async function start(kind: JobKind) {
        clearResult()
        error = await calibration.startJob(data.item, kind)
    }

    async function undo() {
        error = await calibration.undoJob(data.item)
        if (!error) clearResult()
    }

    /** Whether the engine can run the action; automatic eyelid calibration has no job kind yet. */
    function available(action: Action): boolean {
        if (action.kind === 'autoCalibrate' && action.method === 'eyelid') return false

        return calibration.isAvailable(data.item, actionKey(action))
    }
</script>

{#if item}
    <div class="head">
        <Button variant="quiet" aria-label={m.calib_back()} onclick={() => goto('/calibration')}>
            {#snippet icon()}<ArrowLeft size="1.2em" aria-hidden="true" />{/snippet}
        </Button>

        <h1>{title}</h1>

        <Badge tone="info">{m.calib_badge_simulated()}</Badge>

        <!-- A single-side item has no side header to hold the button -->
        {#if item.sides.length === 1 && item.advanced}
            <div class="advanced">
                <Button variant="secondary" onclick={() => goto(`/calibration/${item.id}/${item.sides[0].id}/advanced`)}>
                    {#snippet icon()}<Settings2 size="1em" aria-hidden="true" />{/snippet}
                    {m.calib_advanced()}
                </Button>
            </div>
        {/if}
    </div>

    {#if watch.error}
        <p class="problem" role="alert">{watch.error}</p>
    {/if}

    {#if item.lrSync || item.actions.length > 0 || item.gazeView}
        <div class="top">
            <div class="actions">
                {#if item.lrSync}
                    <div class="sync">
                        <span class="label" id="lr-sync-label">{m.calib_lr_sync()}</span>

                        <div class="slider">
                            <Slider
                                bind:value={() => syncDragged ?? sync, v => dragSync(Array.isArray(v) ? v[0] : v)}
                                min={0}
                                max={100}
                                format={v => `${v}%`}
                                onValueCommit={v => commitSync(Array.isArray(v) ? v[0] : v)}
                                aria-label={m.calib_lr_sync()}
                            />
                        </div>

                        <span class="percent num">{syncDragged ?? sync}%</span>
                    </div>
                {/if}

                {#if item.actions.length > 0}
                    <div class="buttons">
                        {#each item.actions as action (actionKey(action))}
                            {#if action.kind === 'recenter'}
                                <RecenterButton item={item.id} disabled={!available(action)} />

                                <Button variant="secondary" disabled={!available(action) || busy} onclick={resetCenter}>
                                    {#snippet icon()}<RotateCcw size="1em" aria-hidden="true" />{/snippet}
                                    {m.calib_reset_center()}
                                </Button>
                            {:else}
                                <Button
                                    disabled={!available(action) || busy || action.method !== 'lookAround'}
                                    onclick={() => start('lookAround')}
                                >
                                    {m.calib_action_auto()}
                                </Button>
                            {/if}

                            {#if !available(action)}
                                <span class="later">{m.calib_action_coming_later()}</span>
                            {/if}
                        {/each}
                    </div>
                {/if}

                {#if lastJob}
                    <div class="result">
                        {#if lastJob.kind === 'lookAround'}
                            <p class:problem={!lastJob.ok}>
                                {lastJob.ok ? m.calib_job_done() : (lastJob.message ?? m.calib_job_failed())}
                            </p>
                        {/if}

                        {#if lastJob.ok}
                            <Button size="sm" variant="quiet" onclick={undo}>{m.calib_undo()}</Button>
                        {/if}
                    </div>
                {/if}

                {#if error}
                    <p class="problem" role="alert">{error}</p>
                {/if}
            </div>

            {#if item.gazeView}
                <div class="gaze">
                    {#each item.sides as side (side.id)}
                        <GazeView side={side.id} label={layoutLabel(side.label)} />
                    {/each}
                </div>
            {/if}
        </div>
    {/if}

    <div class="sides">
        {#each item.sides as side (side.id)}
            <SideSection {item} {side} header={item.sides.length > 1} onEdit={clearResult} />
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

    .advanced {
        margin-left: auto;
    }

    .top {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        align-items: start;
        gap: var(--s-6);
    }

    .actions {
        display: grid;
        justify-items: start;
        gap: var(--s-4);
    }

    .sync {
        display: grid;
        grid-template-columns: auto minmax(8rem, 1fr) 4ch;
        align-items: center;
        gap: var(--s-3);
        width: 100%;
        max-width: 28rem;
        font-size: var(--fs-sm);
    }

    .label,
    .percent {
        color: var(--ink-dim);
    }

    .percent {
        text-align: right;
    }

    .buttons,
    .result {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-3);
    }

    .later,
    .result p {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .result p.problem {
        color: var(--warn);
    }

    .gaze {
        display: grid;
        grid-template-columns: repeat(2, 12rem);
        gap: var(--s-4);
    }

    .sides {
        display: grid;
        gap: var(--s-5);
    }

    .problem {
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
