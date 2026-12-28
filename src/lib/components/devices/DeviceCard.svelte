<script lang="ts">
    import { getLocale } from '$lib/paraglide/runtime'
    import { m } from '$lib/paraglide/messages'
    import type { DeviceView } from '$lib/api/types'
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
</script>

<button type="button" class="card" aria-pressed={selected} onclick={onselect}>
    <span class="top">
        <span class="name" title={device.name}>{device.name}</span>
        <Badge tone={status.tone}>{statusLabel(status.kind)}</Badge>
    </span>

    <span class="meta num">
        <span>{device.addr ?? m.devices_card_no_address()}</span>
        <span>{shortId(device.deviceId)}</span>
    </span>

    {#if seen !== null}
        <span class="seen">{m.devices_last_seen({ when: formatRelative(seen, now, getLocale()) })}</span>
    {/if}
</button>

<style>
    /* The track gives way to the card's width, so a long name ends in its ellipsis instead of widening the card */
    .card {
        display: grid;
        grid-template-columns: minmax(0, 1fr);
        align-content: start;
        gap: var(--s-1);
        width: 100%;
        padding: var(--s-3);
        border: 0;
        border-radius: var(--r-control);
        background: var(--twilight);
        color: var(--ink);
        text-align: left;
        transition: background-color var(--t-quick) var(--ease);

        &:hover {
            background: var(--twilight-hi);
        }

        /* After the hover rule, so a selected card keeps its tint under the pointer */
        &[aria-pressed='true'] {
            background: var(--moon-soft);

            & .name {
                color: var(--moon);
            }
        }
    }

    /* Name and badge share the first row, as in the detail header */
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
        font-weight: 500;
        transition: color var(--t-quick) var(--ease);
    }

    /* Address and short id: a dot between them, and the pair may wrap in the narrow list */
    .meta {
        display: flex;
        flex-wrap: wrap;
        gap: 0 var(--s-2);
        color: var(--ink-dim);
        font-size: var(--fs-xs);

        & > * + *::before {
            content: '·' / '';
            margin-right: var(--s-2);
            color: var(--ink-faint);
        }
    }

    .seen {
        color: var(--ink-faint);
        font-size: var(--fs-xs);
    }
</style>
