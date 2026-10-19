<script lang="ts">
    import { getStatus } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureAvailability } from '$lib/state/reducer'
    import { Button } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    const action = new Action()

    let hex = $state<string | null>(null)

    const available = $derived(captureAvailability(client.session?.state ?? null).status)

    async function read() {
        const result = await action.run(getStatus)
        if (result !== undefined) hex = result
    }
</script>

<SettingGroup title={m.status_heading()}>
    <SettingRow label={m.status_read()} hint={available ? m.status_read_hint() : m.status_read_needs_device()}>
        {#snippet children()}
            <Button busy={action.pending} disabled={!available} onclick={read}>{m.status_read()}</Button>
        {/snippet}
    </SettingRow>

    {#if action.error}
        <p class="error" role="alert">{action.error}</p>
    {/if}

    {#if hex !== null}
        <pre>{hex === '' ? m.status_empty() : hex}</pre>
    {/if}
</SettingGroup>

<style>
    pre {
        margin: 0;
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-control);
        background: var(--void);
        font-family: var(--font-code);
        font-size: var(--fs-sm);
        overflow-wrap: anywhere;
        white-space: pre-wrap;
        user-select: text;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
