<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { encryption } from '$lib/state/encryption.svelte'

    interface Props {
        /** What the tab needs a connection for. */
        text: string
        /** The selected device, whose last encryption change may explain why the connection is away. */
        deviceId?: string
    }

    let { text, deviceId }: Props = $props()

    // Of this device only: another device's failed change says nothing here
    const failure = $derived(deviceId === undefined ? null : encryption.errorOf(deviceId))
    const reconnectFailure = $derived(deviceId === undefined ? null : (encryption.outcomeOf(deviceId)?.reconnectError ?? null))
</script>

<!-- A quiet line, not a panel: there is nothing here to act on except the connect button in the header -->
<p class="note">{text}</p>

{#if failure !== null}
    <p class="error" role="alert">{failure}</p>
{:else if reconnectFailure}
    <p class="error" role="alert">{m.encryption_reconnect_failed({ error: reconnectFailure })}</p>
{/if}

<style>
    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
