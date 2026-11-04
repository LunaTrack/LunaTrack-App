<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import NotConnected from './NotConnected.svelte'
    import SessionTable from './SessionTable.svelte'

    /** The selected device is connected. */
    let { connected }: { connected: boolean } = $props()
</script>

{#if connected}
    <SessionTable />
{:else}
    <NotConnected text={m.devices_sessions_not_connected()} />
{/if}
