<script lang="ts">
    import { probe } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { app } from '$lib/state/app.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Button } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    const search = new Action()
</script>

<SettingGroup title={m.settings_group_search()}>
    <SettingRow label={m.settings_search()}>
        {#snippet children()}
            <Button busy={search.pending} onclick={() => search.run(probe)}>{m.settings_search_button()}</Button>
        {/snippet}
    </SettingRow>

    {#if search.error}
        <p class="error" role="alert">{search.error}</p>
    {/if}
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
            <p class="none">{m.settings_addresses_unavailable()}</p>
        {/if}
    </SettingGroup>
{/if}

<style>
    .value {
        user-select: text;
    }

    .none {
        color: var(--ink-dim);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
