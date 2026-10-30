<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { app } from '$lib/state/app.svelte'
    import CalibrationEngineGroup from './CalibrationEngineGroup.svelte'
    import DeviceStatusGroup from './DeviceStatusGroup.svelte'
    import FaultsGroup from './FaultsGroup.svelte'
    import LogGroup from './LogGroup.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SimulatorGroup from './SimulatorGroup.svelte'
    import StatsGroup from './StatsGroup.svelte'
</script>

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
<DeviceStatusGroup />
<LogGroup />

<style>
    .note {
        color: var(--ink-dim);
    }
</style>
