<script lang="ts">
    import { onMount } from 'svelte'
    import FilterControls from '$lib/components/calibration/FilterControls.svelte'
    import type { FilterSettings, Global } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Button, NumberStepper, Panel } from '$lib/ui'
    import EyeSettingsGroup from './EyeSettingsGroup.svelte'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
    import VrGroup from './VrGroup.svelte'

    let error = $state<string | null>(null)

    const global = $derived(calibration.calibration?.global)

    onMount(() => {
        void calibration.load()
    })

    /** Send the whole engine-wide settings with some fields replaced. */
    async function change(patch: Partial<Global>) {
        if (!global) return

        error = await calibration.edit({ kind: 'global', global: { ...global, ...patch } })
    }
</script>

{#if global}
    <SettingGroup title={m.settings_group_engine()}>
        <SettingRow label={m.settings_engine_rate()} hint={m.settings_engine_rate_hint()}>
            {#snippet children()}
                <NumberStepper
                    value={global.engineRateHz}
                    min={15}
                    max={240}
                    step={5}
                    suffix={m.unit_fps()}
                    aria-label={m.settings_engine_rate()}
                    decreaseLabel={m.calib_step_decrease()}
                    increaseLabel={m.calib_step_increase()}
                    onCommit={engineRateHz => change({ engineRateHz })}
                />
            {/snippet}
        </SettingRow>
    </SettingGroup>

    <!-- The group's line between its hint and the controls is the block line, so no separator is drawn here -->
    <SettingGroup title={m.settings_group_filter_defaults()}>
        <SettingBlock>
            <p class="hint">{m.settings_filter_defaults_hint()}</p>
        </SettingBlock>

        <SettingBlock>
            <FilterControls
                id="global"
                value={global.filterDefaults}
                allowInherit={false}
                onChange={(filterDefaults: FilterSettings) => change({ filterDefaults })}
            />
        </SettingBlock>
    </SettingGroup>

    <EyeSettingsGroup />

    <VrGroup />

    <SettingGroup title={m.settings_group_gaze_actions()}>
        <SettingRow label={m.settings_recenter_delay()} hint={m.settings_recenter_delay_hint()}>
            {#snippet children()}
                <NumberStepper
                    value={global.recenterDelaySec}
                    min={1}
                    max={15}
                    step={1}
                    suffix={m.unit_seconds()}
                    aria-label={m.settings_recenter_delay()}
                    decreaseLabel={m.calib_step_decrease()}
                    increaseLabel={m.calib_step_increase()}
                    onCommit={recenterDelaySec => change({ recenterDelaySec })}
                />
            {/snippet}
        </SettingRow>

        <SettingRow label={m.settings_auto_calibrate_duration()} hint={m.settings_auto_calibrate_duration_hint()}>
            {#snippet children()}
                <NumberStepper
                    value={global.autoCalibrateSec}
                    min={10}
                    max={120}
                    step={5}
                    suffix={m.unit_seconds()}
                    aria-label={m.settings_auto_calibrate_duration()}
                    decreaseLabel={m.calib_step_decrease()}
                    increaseLabel={m.calib_step_increase()}
                    onCommit={autoCalibrateSec => change({ autoCalibrateSec })}
                />
            {/snippet}
        </SettingRow>
    </SettingGroup>

    {#if error}
        <p class="error" role="alert">{error}</p>
    {/if}
{:else if calibration.error}
    <Panel>
        <div class="failed" role="alert">
            <p>{m.calib_load_failed()}</p>
            <p class="hint">{calibration.error}</p>

            <Button onclick={() => calibration.load()}>{m.calib_retry()}</Button>
        </div>
    </Panel>
{:else}
    <Panel>
        <p class="hint">{m.calib_loading()}</p>
    </Panel>
{/if}

<style>
    .hint {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--warn);
        font-size: var(--fs-sm);
    }

    .failed {
        display: grid;
        justify-items: start;
        gap: var(--s-2);
    }
</style>
