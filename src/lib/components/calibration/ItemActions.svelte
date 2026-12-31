<script lang="ts">
    import { onMount } from 'svelte'
    import { showVrCheck, startVrCalibration, toError } from '$lib/api/commands'
    import type { Action, Item, JobKind, VrText } from '$lib/api/types'
    import { layoutLabel } from '$lib/calibration/labels'
    import { drawGuide, drawResult } from '$lib/calibration/vr-text'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { actionKey, DEFAULT_MAX_DIVERGENCE, hasMaxDivergence, jobKindOf } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { vr } from '$lib/state/vr.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Button, ConfirmButton, Switch, ValueSlider } from '$lib/ui'
    import SettingBlock from '$lib/components/settings/SettingBlock.svelte'
    import SettingGroup from '$lib/components/settings/SettingGroup.svelte'
    import SettingRow from '$lib/components/settings/SettingRow.svelte'
    import GazeView from './GazeView.svelte'
    import { sidesWithoutData } from './live'
    import RecenterButton from './RecenterButton.svelte'

    type AutoAction = Extract<Action, { kind: 'autoCalibrate' }>

    interface Props {
        item: Item
        /**
         * Simple mode: automatic calibration of the other items only makes sense there, since it sets what Simple mode
         * shows. The gaze's runs in the headset in either mode and leaves the item on Advanced.
         */
        simple: boolean
    }

    // The page keys this by item, so what the last job did never carries over to another item
    let { item, simple }: Props = $props()

    const itemCalib = $derived(calibration.itemCalib(item.id))
    const sync = $derived(Math.round((itemCalib?.lrSync ?? 0) * 100))
    const divergence = $derived(itemCalib?.maxDivergence ?? DEFAULT_MAX_DIVERGENCE)
    const busy = $derived(calibration.job !== null)

    // A job would only measure old values. With one side still alive it can calibrate that side.
    const noData = $derived(sidesWithoutData(calibration.live, item.id).length === item.sides.length)

    const recenters = $derived(item.actions.filter(action => action.kind === 'recenter'))
    const autos = $derived(item.actions.filter((action): action is AutoAction => action.kind === 'autoCalibrate'))

    // The gaze is calibrated against dots in the headset, so its Auto calibrate needs SteamVR
    const inVr = $derived(item.id === 'gaze')

    onMount(() => vr.use())

    /** Each side's dot fit and check, for the lines that say how well it landed. */
    const fits = $derived(
        inVr
            ? item.sides.flatMap(side => {
                  const calib = itemCalib?.sides[side.id]

                  return calib?.gazeFit ? [{ side, fit: calib.gazeFit, check: calib.gazeCheck ?? null }] : []
              })
            : []
    )
    const hasCheck = $derived(fits.some(({ check }) => check))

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

        if (result.kind !== 'gazeAuto' || !result.ok) return

        // The check's result shows in the headset too, where the user is looking
        void showCheck()

        // What the headset's calibration made is a graph fit, which only Advanced shows
        if (!settings.isAdvanced(item.id)) {
            void settings.setAdvanced(item.id, true).then(error => {
                if (error) toasts.error(error)
            })
        }
    })

    /** Forget what the last job did, because the user changed something since. */
    export function clearResult() {
        lastJob = null
    }

    // Each step of the drag is shown and previewed; the last one is saved
    function dragSync(percent: number) {
        clearResult()
        calibration.preview({ kind: 'lrSync', item: item.id, value: percent / 100 }, message => toasts.error(message))
    }

    async function commitSync(percent: number) {
        clearResult()

        const error = await calibration.edit({ kind: 'lrSync', item: item.id, value: percent / 100 })
        if (error) toasts.error(error)
    }

    // The same as the sync slider: each step is previewed, and the last one is saved
    function dragDivergence(value: number) {
        clearResult()
        calibration.preview({ kind: 'maxDivergence', item: item.id, maxDivergence: { ...divergence, value } }, message =>
            toasts.error(message)
        )
    }

    async function commitDivergence(value: number) {
        clearResult()

        const error = await calibration.edit({ kind: 'maxDivergence', item: item.id, maxDivergence: { ...divergence, value } })
        if (error) toasts.error(error)
    }

    async function toggleDivergence(enabled: boolean) {
        clearResult()

        const error = await calibration.edit({
            kind: 'maxDivergence',
            item: item.id,
            maxDivergence: { ...divergence, enabled }
        })
        if (error) toasts.error(error)
    }

    // The gaze's center from five dots in the headset; its overlay and result line work as for the other VR jobs
    async function preciseRecenter() {
        clearResult()

        try {
            await startVrCalibration('preciseRecenter')
        } catch (error) {
            toasts.error(toError(error).message)
        }
    }

    async function resetCenter() {
        clearResult()

        const error = await calibration.edit({ kind: 'resetCenter', item: item.id })
        if (error) toasts.error(error)
    }

    async function start(kind: JobKind) {
        clearResult()

        // The eyelids are measured looking at a dot in the headset when SteamVR is there, so the gaze stays ahead
        if (kind === 'eyelid' && vr.connected) {
            await startGuided('eyelid')

            return
        }

        const error = await calibration.startJob(item.id, kind)
        if (error) toasts.error(error)
    }

    async function startInVr() {
        clearResult()

        await startGuided('auto')
    }

    /** Start a calibration that goes step by step in the headset, with its instructions in the app's language. */
    async function startGuided(kind: 'auto' | 'eyelid') {
        try {
            await startVrCalibration(kind, await drawGuide(kind))
        } catch (error) {
            toasts.error(toError(error).message)
        }
    }

    async function showCheck() {
        try {
            // Right after a calibration the store may still hold the check before it
            await calibration.reload()

            await showVrCheck([await checkText('left'), await checkText('right')])
        } catch (error) {
            toasts.error(toError(error).message)
        }
    }

    /** How far off an eye was in the last check, as the headset shows it; null without a check. */
    async function checkText(sideId: string): Promise<VrText | null> {
        const side = item.sides.find(({ id }) => id === sideId)
        const check = calibration.itemCalib(item.id)?.sides[sideId]?.gazeCheck
        if (!side || !check) return null

        return drawResult(m.calib_vr_check_eye({ side: layoutLabel(side.label), deg: check.medianDeg.toFixed(1) }))
    }

    async function togglePreview() {
        const error = await vr.setPreview(!vr.status?.preview)

        if (error) toasts.error(error)
    }

    async function undo() {
        const error = await calibration.undoJob(item.id)

        if (error) toasts.error(error)
        else clearResult()
    }

    /** Whether the engine can run the action. */
    function available(action: Action): boolean {
        return calibration.isAvailable(item.id, actionKey(action))
    }
</script>

<!-- The L/R controls live in their own group below, so this block is only for actions and the gaze view -->
{#if item.actions.length > 0 || item.gazeView}
    <div class="top">
        <div class="controls">
            <!-- Grouped by purpose; a narrow page wraps whole groups, never single buttons -->
            {#if item.actions.length > 0}
                <div class="groups">
                    <div class="group" role="group" aria-label={m.calib_group_calibrate()}>
                        <div class="row">
                            {#each autos as action (actionKey(action))}
                                {#if inVr}
                                    <Button
                                        variant="primary"
                                        disabled={!vr.connected || !available(action) || busy || noData}
                                        onclick={startInVr}
                                        {@attach tourTarget(`auto:${item.id}`)}
                                    >
                                        {m.calib_action_auto()}
                                    </Button>
                                {:else}
                                    <Button
                                        variant="primary"
                                        disabled={!simple || !available(action) || busy || noData}
                                        title={simple ? undefined : m.calib_auto_simple_only()}
                                        onclick={() => start(jobKindOf(action.method))}
                                        {@attach tourTarget(`auto:${item.id}`)}
                                    >
                                        {m.calib_action_auto()}
                                    </Button>
                                {/if}
                            {/each}

                            <!-- Offered only while the last job can be taken back -->
                            <Button variant="quiet" disabled={!lastJob?.ok} onclick={undo}>{m.calib_undo()}</Button>
                        </div>
                    </div>

                    {#if recenters.length > 0}
                        <div class="group" role="group" aria-label={m.calib_group_center()}>
                            <div class="row">
                                {#each recenters as action (actionKey(action))}
                                    <!-- Next to the precise one, the one-dot recenter is the fast one -->
                                    <RecenterButton item={item.id} fast={inVr} disabled={!available(action) || noData} />

                                    {#if inVr}
                                        <Button
                                            variant="secondary"
                                            disabled={!vr.connected || !available(action) || busy || noData}
                                            title={m.calib_recenter_precise_hint()}
                                            onclick={preciseRecenter}
                                        >
                                            {m.calib_recenter_precise()}
                                        </Button>
                                    {/if}

                                    <ConfirmButton
                                        size="md"
                                        label={m.calib_reset_center()}
                                        question={m.calib_reset_center_confirm()}
                                        action={m.common_reset()}
                                        disabled={!available(action) || busy}
                                        onConfirm={resetCenter}
                                    />
                                {/each}
                            </div>
                        </div>
                    {/if}

                    <!-- The live gaze over the dot grid in the headset, and the last check there; a calibration that starts
                         ends the preview -->
                    {#if inVr}
                        <div class="group" role="group" aria-label={m.calib_group_view()}>
                            <div class="row">
                                <Button
                                    variant="secondary"
                                    disabled={!vr.connected || busy}
                                    aria-pressed={vr.status?.preview ?? false}
                                    onclick={togglePreview}
                                >
                                    {vr.status?.preview ? m.calib_vr_preview_stop() : m.calib_vr_preview()}
                                </Button>

                                {#if hasCheck}
                                    <Button variant="secondary" disabled={!vr.connected || busy} onclick={showCheck}>
                                        {m.calib_vr_check_show()}
                                    </Button>
                                {/if}
                            </div>
                        </div>
                    {/if}
                </div>

                {#each item.actions as action (actionKey(action))}
                    {#if !available(action)}
                        <span class="later">{m.calib_action_coming_later()}</span>
                    {/if}
                {/each}
            {/if}

            <!-- Without SteamVR the gaze's Auto calibrate stays off; this says why. The connection itself is automatic. -->
            {#if inVr && autos.length > 0 && vr.status && !vr.connected}
                <p class="note" transition:reveal>
                    {#if vr.status.runtime !== 'installed'}
                        {m.calib_vr_auto_missing()}
                    {:else if vr.status.autoConnect}
                        {m.calib_vr_auto_waiting()}
                    {:else}
                        {m.calib_vr_auto_disconnected()}
                    {/if}
                </p>
            {/if}

            {#each fits as { side, fit, check } (side.id)}
                <p class="note" transition:reveal>
                    {m.calib_vr_fit({
                        side: layoutLabel(side.label),
                        deg: fit.rmsDeg.toFixed(1),
                        used: fit.dotsUsed,
                        total: fit.dotsTotal
                    })}
                    {#if check}
                        <br />
                        {m.calib_vr_check({
                            median: check.medianDeg.toFixed(1),
                            max: check.maxDeg.toFixed(1),
                            count: check.dots.length
                        })}
                    {/if}
                </p>
            {/each}

            <!-- A failed job leaves its reason here, since it is still true after the toast is gone -->
            <!-- Every automatic job reports here; a recenter reports as a toast instead -->
            {#if lastJob && lastJob.kind !== 'recenter'}
                <p class="result" class:problem={!lastJob.ok} role={lastJob.ok ? undefined : 'alert'} transition:reveal>
                    <!-- A success can carry a note, such as an eye that didn't open wide -->
                    {#if lastJob.ok}
                        {lastJob.message ? m.calib_job_done_note({ note: lastJob.message }) : m.calib_job_done()}
                    {:else}
                        {lastJob.message ?? m.calib_job_failed()}
                    {/if}
                </p>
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

<!-- A full-width group, so the sliders share one column; rows appear only when the item has them -->
{#if item.lrSync}
    <SettingGroup title={m.calib_lr_group()}>
        <SettingRow label={m.calib_lr_sync()} hint={m.calib_lr_sync_hint()}>
            {#snippet children()}
                <ValueSlider
                    value={sync}
                    min={0}
                    max={100}
                    suffix="%"
                    aria-label={m.calib_lr_sync()}
                    onInput={dragSync}
                    onCommit={commitSync}
                />
            {/snippet}
        </SettingRow>

        {#if hasMaxDivergence(item)}
            <!-- The largest difference is the value of the switch above it, so the two share one block -->
            <SettingBlock>
                <SettingRow label={m.calib_max_divergence()} hint={m.calib_max_divergence_hint()}>
                    {#snippet children({ labelId })}
                        <Switch checked={divergence.enabled} aria-labelledby={labelId} onCheckedChange={toggleDivergence} />
                    {/snippet}
                </SettingRow>

                {#if divergence.enabled}
                    <div transition:reveal>
                        <SettingRow label={m.calib_max_divergence_value()}>
                            {#snippet children()}
                                <ValueSlider
                                    value={divergence.value}
                                    min={0.05}
                                    max={2}
                                    step={0.05}
                                    decimals={2}
                                    aria-label={m.calib_max_divergence_value()}
                                    onInput={dragDivergence}
                                    onCommit={commitDivergence}
                                />
                            {/snippet}
                        </SettingRow>
                    </div>
                {/if}
            </SettingBlock>
        {/if}
    </SettingGroup>
{/if}

<style>
    .top {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-4);
    }

    .controls {
        display: flex;
        flex: 1 1 20rem;
        flex-direction: column;
        justify-content: center;
        gap: var(--s-4);
        min-width: 0;
    }

    .groups {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-3) var(--s-5);
    }

    /* A group's buttons stay on one line; the groups wrap instead */
    .row {
        display: flex;
        align-items: center;
        gap: var(--s-2);
    }

    .later,
    .note,
    .result {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .result.problem {
        color: var(--warn);
    }

    .gaze {
        display: flex;
        gap: var(--s-3);

        & :global(figure) {
            width: 132px;
        }
    }
</style>
