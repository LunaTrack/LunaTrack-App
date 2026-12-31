<script lang="ts">
    import type { CaptureView } from '$lib/api/types'
    import { enterSetup } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { TARGET_GLOBAL } from '$lib/state/config'
    import { update } from '$lib/state/update.svelte'
    import { ConfirmButton, Panel } from '$lib/ui'
    import EncryptionGroup from '../settings/EncryptionGroup.svelte'
    import { DP } from '../settings/params'
    import ParamRows from '../settings/ParamRows.svelte'
    import SettingRow from '../settings/SettingRow.svelte'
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

    const setup = new Action()
</script>

{#if shown}
    <Panel>
        {#snippet heading()}{m.config_network_group()}{/snippet}

        <ParamRows
            domain="device"
            store={form.store}
            params={[DP.WIFI_BAND]}
            target={() => TARGET_GLOBAL}
            read={(param, id) => form.draft.value(param, id)}
            write={(_param, _id, value) => form.editBand(Number(value))}
            disabled={form.draft.pending || !connected}
            {capture}
        />

        <SettingRow label={m.config_enter_setup()} hint={m.config_enter_setup_hint()}>
            {#snippet children()}
                <ConfirmButton
                    label={m.config_enter_setup()}
                    question={m.config_enter_setup_confirm()}
                    tone="primary"
                    disabled={setup.pending || update.active || !connected}
                    onConfirm={() => setup.runToast(enterSetup)}
                />
            {/snippet}
        </SettingRow>
    </Panel>

    <EncryptionGroup />

    <FormActions {form} disabled={update.active || !connected} />
{:else}
    <NotConnected text={m.config_device_not_connected()} {deviceId} />
{/if}
