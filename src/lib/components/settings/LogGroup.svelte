<script lang="ts">
    import { untrack } from 'svelte'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { Button } from '$lib/ui'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'

    let list: HTMLElement | undefined = $state()

    // The newest line stays in view, unless the user has scrolled up to read. Asked before the new line makes the list
    // longer, and answered after. The list opens at its end.
    let following = true

    $effect.pre(() => {
        void client.log

        // Untracked: the list has not been scrolled to its end yet when it first comes up
        const el = untrack(() => list)

        if (el) following = el.scrollHeight - el.scrollTop - el.clientHeight < 24
    })

    $effect(() => {
        void client.log

        if (list && following) list.scrollTop = list.scrollHeight
    })
</script>

<SettingGroup title={m.log_heading()}>
    <!-- The count and the clear button are about this list, so the list and they share one block -->
    <SettingBlock>
        <div class="bar">
            <p class="count num">{m.log_count({ count: client.log.length })}</p>

            <Button size="sm" disabled={client.log.length === 0} onclick={() => client.clearLog()}>
                {m.log_clear()}
            </Button>
        </div>

        <div bind:this={list} class="log" role="log">
            {#each client.log as line, i (i)}
                <p class="line">
                    <span class="dot {line.level}" role="img" aria-label={line.level}></span>
                    <span class="time num">{new Date(line.tsUnixMs).toLocaleTimeString()}</span>
                    <span class="message">{line.message}</span>
                </p>
            {:else}
                <p class="empty">{m.log_empty()}</p>
            {/each}
        </div>
    </SettingBlock>
</SettingGroup>

<style>
    .bar {
        display: flex;
        align-items: center;
        justify-content: space-between;
    }

    .count {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .log {
        display: grid;
        align-content: start;
        gap: var(--s-1);
        max-height: 22rem;
        padding: var(--s-3);
        overflow-y: auto;
        border-radius: var(--r-control);
        background: var(--void);
        font-size: var(--fs-sm);
        user-select: text;
    }

    .line {
        display: grid;
        grid-template-columns: auto auto minmax(0, 1fr);
        align-items: baseline;
        gap: var(--s-3);
    }

    .dot {
        --tone: var(--moon);

        width: 8px;
        height: 8px;
        border-radius: 50%;
        background: var(--tone);

        &.warn {
            --tone: var(--warn);
        }

        &.error {
            --tone: var(--bad);
        }
    }

    .time {
        color: var(--ink-faint);
        font-size: var(--fs-xs);
    }

    .message {
        overflow-wrap: anywhere;
    }

    .empty {
        color: var(--ink-faint);
    }
</style>
