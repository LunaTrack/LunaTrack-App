<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { frameRates } from '$lib/state/frames.svelte'
    import { sessionSummary, statusLabel } from '$lib/state/status'

    const summary = $derived(
        sessionSummary(
            client.session,
            client.devices,
            frameRates.fps,
            client.stats?.streams.map(s => s.excluded)
        )
    )
</script>

<a class="pill {summary.tone}" href="/devices">
    <span class="dot" aria-hidden="true"></span>

    {#if summary.name !== null}
        <span class="name">{summary.name}</span>
        <span class="state">{statusLabel(summary.stateKind)}</span>

        {#if summary.fps !== null}
            <span class="state num">{m.status_fps({ fps: summary.fps })}</span>
        {/if}
    {:else}
        <span class="name">{m.status_no_device()}</span>
    {/if}
</a>

<style>
    .pill {
        --tone: var(--ink-faint);

        display: flex;
        align-items: center;
        gap: var(--s-3);
        padding: var(--s-2) var(--s-4);
        border-radius: var(--r-pill);
        background: var(--dusk);
        font-size: var(--fs-sm);
        text-decoration: none;
        transition: background-color 120ms var(--ease);

        &:hover {
            background: var(--twilight);
        }

        &.ok {
            --tone: var(--ok);
        }

        &.warn {
            --tone: var(--warn);
        }

        &.bad {
            --tone: var(--bad);
        }

        &.info {
            --tone: var(--info);
        }

        &.moon {
            --tone: var(--moon);
        }
    }

    .dot {
        width: 8px;
        height: 8px;
        border-radius: 50%;
        background: var(--tone);
    }

    .name {
        color: var(--ink);
    }

    .state {
        color: var(--ink-dim);
    }
</style>
