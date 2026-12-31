<script lang="ts">
    import {
        connect,
        connectWithoutEncryption,
        disconnect,
        forget,
        isEncryptionRefusedError,
        isInUseError
    } from '$lib/api/commands'
    import type { DeviceView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureOf } from '$lib/state/config'
    import { encryption } from '$lib/state/encryption.svelte'
    import { statusLabel, type DeviceStatus } from '$lib/state/status'
    import { toasts } from '$lib/state/toast.svelte'
    import { update } from '$lib/state/update.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Badge, Button, ConfirmButton, Tabs } from '$lib/ui'
    import ConfigurationTab from './ConfigurationTab.svelte'
    import type { DeviceForm } from './deviceForm'
    import type { DeviceInfo } from './deviceInfo.svelte'
    import DeviceNotices from './DeviceNotices.svelte'
    import { firmwareShown, formShown, ownsSession, primaryAction } from './devices'
    import FirmwareTab from './FirmwareTab.svelte'
    import ForgetDialog from './ForgetDialog.svelte'
    import NetworkTab from './NetworkTab.svelte'
    import OverviewTab from './OverviewTab.svelte'
    import PairDialog from './PairDialog.svelte'
    import SessionsTab from './SessionsTab.svelte'
    import StatusTab from './StatusTab.svelte'
    import TakeoverDialog from './TakeoverDialog.svelte'

    interface Props {
        device: DeviceView
        status: DeviceStatus
        /** Current time in Unix milliseconds, so "last seen" stays fresh. */
        now: number
        /** The parameter form. The page holds it, since a tab's content is gone when the tab changes. */
        form: DeviceForm
        /** `DEVICE_INFO`, held by the page for the same reason. */
        info: DeviceInfo
        /** The device the running or last firmware update began on, if known. */
        updateDevice: string | null
        /** The value of the open tab. */
        tab: string
    }

    let { device, status, now, form, info, updateDevice, tab = $bindable() }: Props = $props()

    const action = new Action()

    let pairOpen = $state(false)
    let forgetOpen = $state(false)
    let takeoverOpen = $state(false)
    let withoutEncryption = false

    const primary = $derived(primaryAction(device))

    // Everything but the overview belongs to the device of the session, and must not show under another device's header.
    const owns = $derived(ownsSession(client.session, device.deviceId))
    const capture = $derived(owns ? captureOf(client.session) : null)
    const connected = $derived(capture !== null)
    const shown = $derived(
        formShown({
            owns,
            capture,
            encryptionPending: encryption.pending,
            sessionKind: client.session?.state.kind
        })
    )

    // The status and sessions of a device that is only reconnecting are still its own: the popups they replace stayed
    // open for as long as the device counted as connected.
    const connectedHere = $derived(owns && device.connected)

    const updateShown = $derived(
        firmwareShown({
            selected: device.deviceId,
            session: client.session?.deviceId ?? null,
            updateDevice,
            connected: captureOf(client.session) !== null,
            updating: update.phase !== null
        })
    )

    const tabs = [
        { value: 'overview', label: m.devices_tab_overview() },
        { value: 'status', label: m.devices_tab_status() },
        { value: 'configuration', label: m.devices_tab_configuration() },
        { value: 'network', label: m.devices_tab_network() },
        { value: 'firmware', label: m.devices_tab_firmware() },
        { value: 'sessions', label: m.devices_tab_sessions() }
    ]

    // Never takes over at first: that also succeeds when this client's own session is what holds the device. Only an
    // IN_USE refusal turns into the takeover question; any other failure (wrong session, timeout) shows as is.
    async function connectDevice(plaintext = false, takeover = false) {
        // The takeover question comes back here, and must not lose this choice.
        withoutEncryption = plaintext

        await action.run(() =>
            plaintext ? connectWithoutEncryption(device.deviceId, takeover) : connect(device.deviceId, takeover)
        )

        // The refusal is what names the holder, so the dialog reads device.inUseBy reactively once it arrives.
        if (isInUseError(action.error)) {
            takeoverOpen = true
        } else if (!isEncryptionRefusedError(action.error) && action.error !== null) {
            // The encryption refusal has its notice, with the way out beside it; other failures are news for a moment.
            toasts.error(action.error)
        }

        action.error = null
    }
</script>

<div class="detail">
    <header>
        <h1>{device.name}</h1>
        <Badge tone={status.tone}>{statusLabel(status.kind)}</Badge>

        <div class="actions">
            {#if primary === 'disconnect'}
                <Button busy={action.pending} disabled={update.active} onclick={() => action.runToast(disconnect)}>
                    {m.devices_disconnect()}
                </Button>
            {:else if primary === 'pair'}
                <Button variant="primary" onclick={() => (pairOpen = true)} {@attach tourTarget('devicePair')}>
                    {m.devices_pair()}
                </Button>
            {:else}
                {#if device.encryptionRefused}
                    <ConfirmButton
                        label={m.devices_connect_plaintext()}
                        question={m.devices_connect_plaintext_confirm()}
                        action={m.devices_connect()}
                        disabled={action.pending || !device.discovered}
                        onConfirm={() => connectDevice(true)}
                    />
                {/if}

                <Button
                    variant="primary"
                    busy={action.pending}
                    disabled={!device.discovered}
                    onclick={() => connectDevice()}
                    {@attach tourTarget('deviceConnect')}
                >
                    {m.devices_connect()}
                </Button>
            {/if}
        </div>
    </header>

    <Tabs bind:value={tab} {tabs} aria-label={m.devices_tabs_label()}>
        {#snippet children(current)}
            <div class="scroll">
                <!-- Under the tabs and above the panel, so they read as news about the device whichever tab is open -->
                <DeviceNotices {device} {status} />

                <div class="tab arrive">
                    {#if current === 'overview'}
                        <OverviewTab
                            {device}
                            {now}
                            busy={action.pending}
                            onpair={() => (pairOpen = true)}
                            onforget={() => (forgetOpen = true)}
                        />
                    {:else if current === 'status'}
                        <StatusTab connected={connectedHere} />
                    {:else if current === 'configuration'}
                        <ConfigurationTab deviceId={device.deviceId} {form} {shown} {connected} {capture} />
                    {:else if current === 'network'}
                        <NetworkTab deviceId={device.deviceId} {form} {shown} {connected} {capture} />
                    {:else if current === 'firmware'}
                        <FirmwareTab {info} {updateShown} {connected} />
                    {:else if current === 'sessions'}
                        <SessionsTab connected={connectedHere} />
                    {/if}
                </div>
            </div>
        {/snippet}
    </Tabs>
</div>

<PairDialog bind:open={pairOpen} deviceId={device.deviceId} deviceName={device.name} holder={device.inUseBy} />

<ForgetDialog bind:open={forgetOpen} deviceName={device.name} onconfirm={() => action.runToast(() => forget(device.deviceId))} />

<TakeoverDialog
    bind:open={takeoverOpen}
    deviceName={device.name}
    holder={device.inUseBy}
    onconfirm={() => connectDevice(withoutEncryption, true)}
/>

<style>
    /* The header and the tabs stay; the tab's panel scrolls by itself, so a long form never hides the connect button */
    .detail {
        display: flex;
        flex-direction: column;
        gap: var(--s-4);
        height: 100%;
        padding-top: var(--s-5);

        & > :global(.lt-tabs) {
            flex: 1;
        }

        & :global(.lt-tab-list) {
            max-width: calc(100% - 2 * var(--s-6));
            margin-inline: var(--s-6);
        }

        & :global(.lt-tab-panel) {
            overflow-y: auto;
        }
    }

    header {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2) var(--s-3);
        padding-inline: var(--s-6);
        animation: lt-fade var(--t-mid) var(--ease);
    }

    h1 {
        min-width: 0;
        font-size: var(--fs-xl);
        overflow-wrap: anywhere;
    }

    /* The action sits at the right end of the name row */
    .actions {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);
        margin-left: auto;

        &:empty {
            display: none;
        }
    }

    .scroll,
    .tab {
        display: flex;
        flex-direction: column;
        gap: var(--s-4);

        & > :global(*) {
            flex: none;
        }
    }

    .scroll {
        min-height: 100%;
        padding: 0 var(--s-6) var(--s-6);

        /* Fills the panel, so a form's bar can sit at the bottom of a short one */
        & > .tab {
            flex: 1 0 auto;
        }
    }
</style>
