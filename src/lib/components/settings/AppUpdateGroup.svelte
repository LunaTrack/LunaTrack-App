<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { appUpdate } from '$lib/state/appUpdate.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { Switch } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
</script>

<SettingGroup title={m.settings_updates()}>
    <SettingRow label={m.settings_updates_auto()} hint={m.settings_updates_auto_hint()}>
        {#snippet children({ labelId })}
            <Switch
                checked={settings.value.checkUpdates}
                aria-labelledby={labelId}
                onCheckedChange={enabled => appUpdate.setAutomatic(enabled)}
            />
        {/snippet}
    </SettingRow>

    <!-- Without the automatic check nothing is found at the start -->
    <SettingRow label={m.settings_updates_popup()} hint={m.settings_updates_popup_hint()}>
        {#snippet children({ labelId })}
            <Switch
                checked={settings.value.updatePopup}
                disabled={!settings.value.checkUpdates}
                aria-labelledby={labelId}
                onCheckedChange={updatePopup => void settings.update({ updatePopup })}
            />
        {/snippet}
    </SettingRow>
</SettingGroup>
