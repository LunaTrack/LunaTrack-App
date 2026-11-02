<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { app } from '$lib/state/app.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Switch } from '$lib/ui'
    import CalibrationEngineGroup from './CalibrationEngineGroup.svelte'
    import FaultsGroup from './FaultsGroup.svelte'
    import LogGroup from './LogGroup.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
    import SimulatorGroup from './SimulatorGroup.svelte'
    import StatsGroup from './StatsGroup.svelte'
</script>

<SettingGroup title={m.settings_developer_mode_group()}>
    <SettingRow label={m.settings_developer_mode()} hint={m.settings_developer_mode_hint()}>
        {#snippet children({ labelId })}
            <Switch
                checked={settings.value.developerMode}
                aria-labelledby={labelId}
                onCheckedChange={developerMode => void settings.update({ developerMode })}
            />
        {/snippet}
    </SettingRow>
</SettingGroup>

{#if settings.value.developerMode}
    {#if app.buildInfo?.embeddedSim}
        <SimulatorGroup />
        <FaultsGroup />
    {:else}
        <SettingGroup title={m.sim_heading()}>
            <p class="note">{m.sim_not_built()}</p>
        </SettingGroup>
    {/if}

    <StatsGroup />
    <CalibrationEngineGroup />
    <LogGroup />
{/if}

<style>
    .note {
        color: var(--ink-dim);
    }
</style>
