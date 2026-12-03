<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { app } from '$lib/state/app.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Switch } from '$lib/ui'
    import CalibrationEngineGroup from './CalibrationEngineGroup.svelte'
    import FaultsGroup from './FaultsGroup.svelte'
    import LogGroup from './LogGroup.svelte'
    import MjpegBridgeGroup from './MjpegBridgeGroup.svelte'
    import SettingBlock from './SettingBlock.svelte'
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
    <SettingGroup title={m.settings_group_addresses()}>
        {#if app.networkInfo}
            <SettingRow label={m.settings_discovery_address()}>
                {#snippet children()}
                    <span class="num value">{app.networkInfo?.discoveryAddr}</span>
                {/snippet}
            </SettingRow>

            <SettingRow label={m.settings_control_address()}>
                {#snippet children()}
                    <span class="num value">{app.networkInfo?.controlAddr}</span>
                {/snippet}
            </SettingRow>

            <SettingRow label={m.settings_data_port()}>
                {#snippet children()}
                    <span class="num value">{app.networkInfo?.dataPort}</span>
                {/snippet}
            </SettingRow>
        {:else}
            <SettingBlock>
                <p class="note">{m.settings_addresses_unavailable()}</p>
            </SettingBlock>
        {/if}
    </SettingGroup>

    {#if app.buildInfo?.embeddedSim}
        <SimulatorGroup />
        <FaultsGroup />
    {:else}
        <SettingGroup title={m.sim_heading()}>
            <SettingBlock>
                <p class="note">{m.sim_not_built()}</p>
            </SettingBlock>
        </SettingGroup>
    {/if}

    <MjpegBridgeGroup />
    <StatsGroup />
    <CalibrationEngineGroup />
    <LogGroup />
{/if}

<style>
    .note {
        color: var(--ink-dim);
    }

    /* The addresses are there to be copied by hand */
    .value {
        user-select: text;
    }
</style>
