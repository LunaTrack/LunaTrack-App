<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import DeviceInfoGroup from '../settings/DeviceInfoGroup.svelte'
    import UpdateGroup from '../settings/UpdateGroup.svelte'
    import type { DeviceInfo } from './deviceInfo.svelte'
    import NotConnected from './NotConnected.svelte'

    interface Props {
        info: DeviceInfo
        /** The update controls show: the update is this device's and it is connected or has a phase to show. */
        updateShown: boolean
        /** The selected device is connected. */
        connected: boolean
    }

    let { info, updateShown, connected }: Props = $props()
</script>

<!-- An update goes through a restart, which must not hide how it is doing -->
{#if updateShown}
    <UpdateGroup info={info.value} />
{:else}
    <NotConnected text={m.update_not_connected()} />
{/if}

{#if connected}
    <DeviceInfoGroup info={info.value} load={info.load} refresh={() => void info.refresh()} />
{/if}
