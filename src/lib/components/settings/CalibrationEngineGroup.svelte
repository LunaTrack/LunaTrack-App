<script lang="ts">
    import { onMount } from 'svelte'
    import { getCalibrationStats, setSimTrackerRate, toError } from '$lib/api/commands'
    import type { CalibrationStats } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { NumberStepper } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    /** How often the timing figures are read. */
    const POLL_MS = 1000

    let stats = $state.raw<CalibrationStats | null>(null)

    // What the stepper shows; the engine keeps the rate in memory only, so it is read once and then owned here.
    let simRate = $state<number | null>(null)
    let error = $state<string | null>(null)

    async function poll() {
        try {
            stats = await getCalibrationStats()
            simRate ??= stats.simRateHz
        } catch (reason) {
            error = toError(reason).message
        }
    }

    onMount(() => {
        void poll()

        const timer = setInterval(poll, POLL_MS)

        return () => clearInterval(timer)
    })

    async function commitRate(hz: number) {
        simRate = hz

        try {
            await setSimTrackerRate(hz)
            error = null
        } catch (reason) {
            error = toError(reason).message
        }
    }
</script>

<SettingGroup title={m.dev_calibration_heading()}>
    <SettingRow label={m.dev_sim_rate()} hint={m.dev_sim_rate_hint()}>
        {#snippet children()}
            <NumberStepper
                value={simRate ?? 0}
                min={5}
                max={120}
                step={5}
                suffix={` ${m.unit_hz()}`}
                disabled={simRate === null}
                aria-label={m.dev_sim_rate()}
                decreaseLabel={m.calib_step_decrease()}
                increaseLabel={m.calib_step_increase()}
                onCommit={commitRate}
            />
        {/snippet}
    </SettingRow>

    {#if stats}
        <dl>
            <dt>{m.dev_tick_time()}</dt>
            <dd class="num">{m.dev_tick_time_value({ mean: Math.round(stats.tickMeanUs), max: Math.round(stats.tickMaxUs) })}</dd>

            <dt>{m.dev_engine_rate()}</dt>
            <dd class="num">{m.dev_engine_rate_value({ hz: stats.engineRateHz })}</dd>
        </dl>
    {/if}

    {#if error}
        <p class="error" role="alert">{error}</p>
    {/if}
</SettingGroup>

<style>
    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-1) var(--s-6);
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        margin: 0;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
