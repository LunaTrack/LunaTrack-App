<script lang="ts">
    import { setAutoConnect } from '$lib/api/commands'
    import type { DeviceView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { getLocale } from '$lib/paraglide/runtime'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { update } from '$lib/state/update.svelte'
    import { Button, Panel, Switch } from '$lib/ui'
    import { formatRelative, lastSeenMs } from './devices'

    interface Props {
        device: DeviceView
        /** Current time in Unix milliseconds, so "last seen" stays fresh. */
        now: number
        /** The connect, disconnect or forget action of the header is running. */
        busy: boolean
        onpair: () => void
        onforget: () => void
    }

    let { device, now, busy, onpair, onforget }: Props = $props()

    // Auto-connect has its own busy state, so toggling it never touches the pairing buttons.
    const autoAction = new Action()

    // Bumped when saving the switch failed, to rebuild it from the real value.
    let switchReset = $state(0)

    const seen = $derived(lastSeenMs(device, now))

    // Only the connected device has a measured round trip.
    const ping = $derived(device.connected ? (client.stats?.control.pingRttMs ?? null) : null)

    // The device names a holder only when it refused someone; this PC is the user of a device it is connected to.
    const usedBy = $derived(device.inUseBy ?? (device.connected ? m.sessions_this_pc() : null))

    async function toggleAutoConnect(enabled: boolean) {
        const done = await autoAction.runToast(async () => {
            await setAutoConnect(device.deviceId, enabled)

            return true
        })

        if (!done) switchReset += 1
    }
</script>

<div class="panels">
    <Panel>
        {#snippet heading()}{m.devices_connection()}{/snippet}

        <dl>
            {#if usedBy !== null}
                <dt>{m.devices_detail_used_by()}</dt>
                <dd>{usedBy}</dd>
            {/if}

            <dt>{m.devices_detail_address()}</dt>
            <dd class="num">{device.addr ?? m.devices_detail_none()}</dd>

            <dt>{m.devices_detail_id()}</dt>
            <dd class="num id">{device.deviceId}</dd>

            {#if ping !== null}
                <dt>{m.devices_detail_ping()}</dt>
                <dd class="num">{m.devices_detail_ping_value({ ms: ping.toFixed(1) })}</dd>
            {/if}

            <dt>{m.devices_detail_last_seen()}</dt>
            <dd>{seen === null ? m.devices_detail_never() : formatRelative(seen, now, getLocale())}</dd>
        </dl>
    </Panel>

    {#if device.paired}
        <Panel>
            {#snippet heading()}{m.devices_pairing()}{/snippet}

            <div class="auto">
                <p id="auto-connect-label">{m.devices_auto_connect()}</p>

                {#key switchReset}
                    <Switch
                        checked={device.autoConnect}
                        disabled={autoAction.pending}
                        aria-labelledby="auto-connect-label"
                        onCheckedChange={toggleAutoConnect}
                    />
                {/key}
            </div>

            <div class="buttons">
                {#if !device.needsPairing}
                    <!-- A connected tracker stops announcing itself, so it drops out of discovery after a few seconds;
                         pairing still reaches it by probing its known address -->
                    <Button disabled={!device.discovered && !device.connected} onclick={onpair}>{m.devices_repair()}</Button>
                {/if}

                <Button variant="danger" disabled={busy || update.active} onclick={onforget}>{m.devices_forget()}</Button>
            </div>
        </Panel>
    {/if}
</div>

<style>
    /* Side by side where there is room, stacked where there is not */
    .panels {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-start;
        gap: var(--s-4);

        & > :global(.panel) {
            flex: 1 1 18rem;
            min-width: 0;
        }
    }

    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-3) var(--s-5);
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

    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);

        & > :global(.lt-button) {
            flex: 1;
        }
    }
</style>
