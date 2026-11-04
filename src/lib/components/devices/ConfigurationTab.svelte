<script lang="ts">
    import type { CaptureView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { TARGET_GLOBAL, TARGET_STRING } from '$lib/state/config'
    import { settings } from '$lib/state/settings.svelte'
    import { update } from '$lib/state/update.svelte'
    import { Panel } from '$lib/ui'
    import { DP, paramsOf } from '../settings/params'
    import ParamRows from '../settings/ParamRows.svelte'
    import type { DeviceForm } from './deviceForm'
    import FormActions from './FormActions.svelte'
    import NotConnected from './NotConnected.svelte'

    interface Props {
        /** The selected device. */
        deviceId: string
        form: DeviceForm
        /** Whether the form shows at all: connected, or a connection on its way back. */
        shown: boolean
        /** The selected device is connected. */
        connected: boolean
        capture: CaptureView | null
    }

    let { deviceId, form, shown, connected, capture }: Props = $props()

    // The band has its own tab, next to what else can drop the connection. The name leads, since it names the device.
    const ordinary = [
        DP.DEVICE_NAME,
        ...paramsOf('device', 'device', 'apply', false).filter(param => param !== DP.DEVICE_NAME && param !== DP.WIFI_BAND)
    ]
    const developer = paramsOf('device', 'device', 'apply', true)

    const target = (param: number) => (param === DP.DEVICE_NAME ? TARGET_STRING : TARGET_GLOBAL)
</script>

{#if shown}
    <Panel>
        {#snippet heading()}{m.config_device_group()}{/snippet}

        <ParamRows
            domain="device"
            store={form.store}
            params={ordinary}
            {target}
            read={(param, id) => form.draft.value(param, id)}
            write={(param, id, value) => form.draft.edit(param, id, value)}
            disabled={form.draft.pending || !connected}
            {capture}
        />
    </Panel>

    {#if settings.value.developerMode}
        <Panel>
            {#snippet heading()}{m.config_group_developer()}{/snippet}

            <ParamRows
                domain="device"
                store={form.store}
                params={developer}
                {target}
                read={(param, id) => form.draft.value(param, id)}
                write={(param, id, value) => form.draft.edit(param, id, value)}
                disabled={form.draft.pending || !connected}
                {capture}
            />
        </Panel>
    {/if}

    <FormActions {form} disabled={update.active || !connected} />
{:else}
    <NotConnected text={m.config_device_not_connected()} {deviceId} />
{/if}
