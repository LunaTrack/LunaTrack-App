<script lang="ts">
    import { untrack } from 'svelte'
    import { getDeviceInfo } from '$lib/api/commands'
    import type { DeviceInfoView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureOf } from '$lib/state/config'
    import { update } from '$lib/state/update.svelte'
    import DeviceInfoGroup from './DeviceInfoGroup.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import UpdateGroup from './UpdateGroup.svelte'

    const infoLoad = new Action()

    let info = $state.raw<DeviceInfoView | null>(null)

    const connected = $derived(captureOf(client.session) !== null)

    // A request asked for while another runs goes out after it, since the answer on its way may be too old.
    let loadAgain = false

    async function loadInfo() {
        if (infoLoad.pending) {
            loadAgain = true

            return
        }

        info = (await infoLoad.run(getDeviceInfo)) ?? info

        if (loadAgain) {
            loadAgain = false
            void loadInfo()
        }
    }

    // Each connection may be to another device or another image, and so is each new update phase.
    const phaseKind = $derived(update.phase?.kind)

    $effect(() => {
        void phaseKind

        // Untracked: what the load itself changes must not start the next one.
        if (connected) untrack(() => void loadInfo())
    })
</script>

<!-- An update goes through a restart, which must not hide how it is doing -->
{#if connected || update.phase !== null}
    <UpdateGroup {info} />
{:else}
    <SettingGroup title={m.update_group()}>
        <p class="note">{m.update_not_connected()}</p>
    </SettingGroup>
{/if}

{#if connected}
    <DeviceInfoGroup {info} load={infoLoad} refresh={loadInfo} />
{/if}

<style>
    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }
</style>
