<script lang="ts">
    import { getLocale } from '$lib/paraglide/runtime'
    import { m } from '$lib/paraglide/messages'
    import type { DeviceView } from '$lib/api/types'
    import { client } from '$lib/state/client.svelte'
    import { statusLabel, type DeviceStatus } from '$lib/state/status'
    import { Badge } from '$lib/ui'
    import { formatRelative, lastSeenMs, shortId } from './devices'

    interface Props {
        device: DeviceView
        status: DeviceStatus
        selected: boolean
        /** Current time in Unix milliseconds, so "last seen" stays fresh. */
        now: number
        onselect: () => void
    }

    let { device, status, selected, now, onselect }: Props = $props()

    const seen = $derived(lastSeenMs(device, now))

    // Only the connected device has a measured round trip.
    const ping = $derived(device.connected ? (client.stats?.control.pingRttMs ?? null) : null)
</script>

<button type="button" class="card" aria-pressed={selected} onclick={onselect}>
    <span class="top">
        <span class="name" title={device.name}>{device.name}</span>
        <Badge tone={status.tone}>{statusLabel(status.kind)}</Badge>
    </span>

    <span class="live">
        {#if ping !== null}
            <span class="num">{m.devices_card_ping({ ms: ping.toFixed(1) })}</span>
        {/if}
        {#if seen !== null}
            <span>{m.devices_last_seen({ when: formatRelative(seen, now, getLocale()) })}</span>
        {/if}
    </span>

    <span class="ids num">
        {#if device.addr !== null}<span>{device.addr}</span>{/if}
        <span>{shortId(device.deviceId)}</span>
    </span>
</button>

<style>
    .card {
        display: grid;
        align-content: start;
        gap: var(--s-2);
        padding: var(--s-4);
        border: 0;
        border-radius: var(--r-panel);
        background: var(--dusk);
        color: var(--ink);
        text-align: left;
        transition: background-color 120ms var(--ease);

        &:hover {
            background: color-mix(in oklab, var(--twilight) 55%, var(--dusk));
        }

        /* The ring is an inset shadow so the card keeps its size and has no border */
        &[aria-pressed='true'] {
            background: var(--twilight);
            box-shadow: inset 0 0 0 2px var(--moon);
        }
    }

    /* Name and badge share the first row, as in the details panel */
    .top {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);

        /* The badge never wraps to its own row: a long name gives way with an ellipsis instead */
        & > :global(.badge) {
            flex: none;
        }
    }

    .name {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        font-family: var(--font-display);
        font-size: var(--fs-lg);
        letter-spacing: -0.02em;
        line-height: 1.15;
    }

    .ids {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-1) var(--s-3);
        color: var(--ink-faint);
        font-size: var(--fs-xs);
    }

    .live {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-1) var(--s-3);
        min-height: 1lh;
        color: var(--ink-dim);
        font-size: var(--fs-xs);

        /* A bar between ping and last seen; the empty alt text keeps screen readers from reading it */
        & > * + *::before {
            content: '|' / '';
            margin-right: var(--s-3);
            color: var(--ink-faint);
        }
    }
</style>
