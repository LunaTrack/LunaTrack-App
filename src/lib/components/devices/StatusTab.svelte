<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import DeviceStatusGroup from './DeviceStatusGroup.svelte'
    import NotConnected from './NotConnected.svelte'

    /** The selected device is connected. */
    let { connected }: { connected: boolean } = $props()
</script>

{#if connected}
    <DeviceStatusGroup />
{:else}
    <NotConnected text={m.devices_status_not_connected()} />
{/if}
