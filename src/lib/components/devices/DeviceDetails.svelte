<script lang="ts">
    import Info from '@lucide/svelte/icons/info'
    import {
        connect,
        connectWithoutEncryption,
        disconnect,
        forget,
        isEncryptionRefusedError,
        isInUseError,
        setAutoConnect
    } from '$lib/api/commands'
    import type { DeviceView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { getLocale } from '$lib/paraglide/runtime'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { statusLabel, type DeviceStatus } from '$lib/state/status'
    import { update } from '$lib/state/update.svelte'
    import { Badge, Button, ConfirmButton, Panel, Switch } from '$lib/ui'
    import DeviceStatusGroup from './DeviceStatusGroup.svelte'
    import { formatRelative, lastSeenMs, primaryAction } from './devices'
    import ForgetDialog from './ForgetDialog.svelte'
    import PairDialog from './PairDialog.svelte'
    import SessionTable from './SessionTable.svelte'
    import TakeoverDialog from './TakeoverDialog.svelte'

    interface Props {
        device: DeviceView
        status: DeviceStatus
        /** Current time in Unix milliseconds, so "last seen" stays fresh. */
        now: number
    }

    let { device, status, now }: Props = $props()

    const action = new Action()

    // Auto-connect has its own busy state, so toggling it never touches the connect and pairing buttons.
    const autoAction = new Action()

    let pairOpen = $state(false)
    let forgetOpen = $state(false)
    let takeoverOpen = $state(false)
    let withoutEncryption = false

    // Bumped when saving the switch failed, to rebuild it from the real value.
    let switchReset = $state(0)

    // An active device that this client is not connected to is serving another PC.
    const heldElsewhere = $derived(device.active && !device.connected)

    const epoch = $derived.by(() => {
        const session = client.session
        if (session?.deviceId !== device.deviceId || session.state.kind !== 'connected') return null

        return session.state.epoch
    })

    // Set when another PC took this device over, or this device's session was connected from elsewhere.
    const takenOver = $derived.by(() => {
        const session = client.session
        if (session?.deviceId !== device.deviceId || session.state.kind !== 'takenOver') return null

        return session.state
    })

    const seen = $derived(lastSeenMs(device, now))

    const primary = $derived(primaryAction(device))

    const ping = $derived(device.connected ? (client.stats?.control.pingRttMs ?? null) : null)

    async function toggleAutoConnect(enabled: boolean) {
        const done = await autoAction.run(async () => {
            await setAutoConnect(device.deviceId, enabled)

            return true
        })

        if (!done) switchReset += 1
    }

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
            action.error = null
            takeoverOpen = true
        }

        // The notice says this one, with the way out beside it.
        if (isEncryptionRefusedError(action.error)) action.error = null
    }
</script>

<Panel>
    <div class="stack">
        <header>
            <h2>{device.name}</h2>
            <Badge tone={status.tone}>{statusLabel(status.kind)}</Badge>
        </header>

        {#if takenOver}
            <p class="notice">
                <Info size="1.1em" aria-hidden="true" />
                {takenOver.by !== null ? m.devices_notice_taken_over({ holder: takenOver.by }) : m.devices_notice_replaced()}
            </p>
        {:else if heldElsewhere}
            <p class="notice"><Info size="1.1em" aria-hidden="true" />{m.devices_notice_other_pc()}</p>
        {:else if device.encryptionRefused}
            <p class="notice"><Info size="1.1em" aria-hidden="true" />{m.devices_notice_plaintext()}</p>
        {:else if status.kind === 'reconnecting'}
            <p class="notice"><Info size="1.1em" aria-hidden="true" />{m.devices_notice_reconnecting()}</p>
        {:else if status.kind === 'offline'}
            <p class="notice"><Info size="1.1em" aria-hidden="true" />{m.devices_notice_offline()}</p>
        {/if}

        <div class="actions">
            {#if primary === 'disconnect'}
                <Button busy={action.pending} disabled={update.active} onclick={() => action.run(disconnect)}
                    >{m.devices_disconnect()}</Button
                >
            {:else if primary === 'pair'}
                <Button variant="primary" onclick={() => (pairOpen = true)}>{m.devices_pair()}</Button>
            {:else}
                <Button variant="primary" busy={action.pending} disabled={!device.discovered} onclick={() => connectDevice()}>
                    {m.devices_connect()}
                </Button>

                {#if device.encryptionRefused}
                    <ConfirmButton
                        label={m.devices_connect_plaintext()}
                        confirmLabel={m.devices_connect_plaintext_confirm()}
                        disabled={action.pending || !device.discovered}
                        onConfirm={() => connectDevice(true)}
                    />
                {/if}
            {/if}
        </div>

        {#if action.error}
            <p class="error" role="alert">{action.error}</p>
        {/if}

        <dl>
            <dt>{m.devices_detail_status()}</dt>
            <dd>{statusLabel(status.kind)}</dd>

            {#if device.inUseBy !== null}
                <dt>{m.devices_detail_used_by()}</dt>
                <dd>{device.inUseBy}</dd>
            {/if}

            <dt>{m.devices_detail_address()}</dt>
            <dd class="num">{device.addr ?? m.devices_detail_none()}</dd>

            <dt>{m.devices_detail_id()}</dt>
            <dd class="num id">{device.deviceId}</dd>

            {#if epoch !== null}
                <dt>{m.devices_detail_epoch()}</dt>
                <dd class="num">{epoch}</dd>
            {/if}

            {#if ping !== null}
                <dt>{m.devices_detail_ping()}</dt>
                <dd class="num">{m.devices_detail_ping_value({ ms: ping.toFixed(1) })}</dd>
            {/if}

            <dt>{m.devices_detail_last_seen()}</dt>
            <dd>
                {seen === null ? m.devices_detail_never() : formatRelative(seen, now, getLocale())}
            </dd>
        </dl>

        {#if device.connected}
            <!-- Keyed so a reading never shows under another device's name -->
            {#key device.deviceId}
                <DeviceStatusGroup />
                <SessionTable />
            {/key}
        {/if}

        {#if device.paired}
            <div class="auto">
                <div>
                    <p id="auto-connect-label">{m.devices_auto_connect()}</p>
                    <p class="hint">{m.devices_auto_connect_hint()}</p>
                </div>

                {#key switchReset}
                    <Switch
                        checked={device.autoConnect}
                        disabled={autoAction.pending}
                        aria-labelledby="auto-connect-label"
                        onCheckedChange={toggleAutoConnect}
                    />
                {/key}
            </div>

            {#if autoAction.error}
                <p class="error" role="alert">{autoAction.error}</p>
            {/if}

            <!-- The rule sets the destructive actions apart from the everyday ones above -->
            <section class="pairing">
                <h3>{m.devices_pairing()}</h3>

                <div class="actions">
                    {#if !device.needsPairing}
                        <!-- A connected tracker stops announcing itself, so it drops out of discovery after a few
                             seconds; pairing still reaches it by probing its known address -->
                        <Button
                            variant="quiet"
                            disabled={!device.discovered && !device.connected}
                            onclick={() => (pairOpen = true)}
                        >
                            {m.devices_repair()}
                        </Button>
                    {/if}

                    <Button variant="danger" disabled={action.pending || update.active} onclick={() => (forgetOpen = true)}>
                        {m.devices_forget()}
                    </Button>
                </div>
            </section>
        {/if}
    </div>
</Panel>

<PairDialog bind:open={pairOpen} deviceId={device.deviceId} deviceName={device.name} holder={device.inUseBy} />

<ForgetDialog bind:open={forgetOpen} deviceName={device.name} onconfirm={() => action.run(() => forget(device.deviceId))} />

<TakeoverDialog
    bind:open={takeoverOpen}
    deviceName={device.name}
    holder={device.inUseBy}
    onconfirm={() => connectDevice(withoutEncryption, true)}
/>

<style>
    .stack {
        display: grid;
        align-content: start;
        gap: var(--s-5);
    }

    /* The badge sits at the right end of the name row, as on the cards and the capture panel */
    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: var(--s-2) var(--s-3);
    }

    h2 {
        font-size: var(--fs-xl);
        overflow-wrap: anywhere;
    }

    .notice {
        display: flex;
        align-items: flex-start;
        gap: var(--s-3);
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-control);
        background: var(--moon-soft);
        font-size: var(--fs-sm);

        & :global(svg) {
            flex: none;
            margin-top: 0.15em;
            color: var(--moon);
        }
    }

    .actions {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);

        &:empty {
            display: none;
        }
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-2) var(--s-4);
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        margin: 0;
        overflow-wrap: anywhere;
    }

    .id {
        user-select: text;
    }

    .auto {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-4);
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-xs);
    }

    .pairing {
        display: grid;
        gap: var(--s-2);
        padding-top: var(--s-4);
        border-top: 1px solid var(--twilight);

        /* The quiet buttons line their text up with the heading instead of their own padding */
        & .actions {
            margin-left: calc(-1 * var(--s-4));
        }

        & h3 {
            color: var(--ink-dim);
            font-family: var(--font-body);
            font-size: var(--fs-sm);
            font-weight: 500;
            letter-spacing: 0;
        }
    }
</style>
