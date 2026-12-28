<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { settings } from '$lib/state/settings.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { Button } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
</script>

<SettingGroup title={m.tutorial_title()}>
    <SettingRow label={m.settings_tutorial()} hint={m.settings_tutorial_hint()}>
        {#snippet children()}
            <Button onclick={() => tutorial.start()}>
                {settings.value.tutorial === 'new' ? m.settings_tutorial_start() : m.settings_tutorial_restart()}
            </Button>
        {/snippet}
    </SettingRow>
</SettingGroup>
