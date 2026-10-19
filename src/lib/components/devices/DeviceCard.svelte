<script lang="ts">
    import { getLocale } from '$lib/paraglide/runtime'
    import { m } from '$lib/paraglide/messages'
    import type { DeviceView } from '$lib/api/types'
    import { statusLabel, type DeviceStatus } from '$lib/state/status'
    import { Badge } from '$lib/ui'
    import { formatRelative, shortId } from './devices'

    interface Props {
        device: DeviceView
        status: DeviceStatus
        selected: boolean
        /** Current time in Unix milliseconds, so "last seen" stays fresh. */
        now: number
        onselect: () => void
    }

    let { device, status, selected, now, onselect }: Props = $props()
</script>

<button type="button" class="card" aria-pressed={selected} onclick={onselect}>
    <span class="name">{device.name}</span>

    <Badge tone={status.tone}>{statusLabel(status.kind)}</Badge>

    <span class="ids num">
        {#if device.addr !== null}<span>{device.addr}</span>{/if}
        <span>{shortId(device.deviceId)}</span>
    </span>

    <!-- A connected device is live, so when it was last seen adds nothing -->
    {#if !device.connected && device.lastSeenUnixMs !== null}
        <span class="seen">{m.devices_last_seen({ when: formatRelative(device.lastSeenUnixMs, now, getLocale()) })}</span>
    {/if}
</button>

<style>
    .card {
        display: grid;
        justify-items: start;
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

    .name {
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

    .seen {
        color: var(--ink-dim);
        font-size: var(--fs-xs);
    }
</style>
