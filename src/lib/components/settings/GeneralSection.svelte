<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { profile } from '$lib/state/profile.svelte'
    import { Switch } from '$lib/ui'
    import ReleaseCheckGroup from './ReleaseCheckGroup.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
    import TutorialGroup from './TutorialGroup.svelte'
    import VrGroup from './VrGroup.svelte'
</script>

<!-- The Tracking page has the button that saves by hand; where the settings live and saving by itself are set up once -->
<SettingGroup title={m.settings_group_camera()}>
    <SettingRow label={m.profile_auto()} hint={m.profile_note()}>
        {#snippet children({ labelId })}
            <Switch
                checked={profile.value?.autoSave === true}
                disabled={profile.value === null}
                aria-labelledby={labelId}
                onCheckedChange={enabled => profile.setAutoSave(enabled)}
            />
        {/snippet}
    </SettingRow>
</SettingGroup>

<VrGroup />

<ReleaseCheckGroup />

<TutorialGroup />
