<script lang="ts">
    import type { Snippet } from 'svelte'
    import type { Tone } from './tone'

    interface Props {
        tone?: Tone
        children: Snippet
    }

    let { tone = 'neutral', children }: Props = $props()
</script>

<span class="badge {tone}">
    <span class="dot" aria-hidden="true"></span>
    {@render children()}
</span>

<style>
    .badge {
        --tone: var(--ink-faint);

        display: inline-flex;
        align-items: center;
        gap: var(--s-2);
        padding: 2px var(--s-3);
        border-radius: var(--r-pill);
        /* Tinted by its own tone, so it stands out on any surface, including a selected card */
        background: color-mix(in oklab, var(--tone) 14%, var(--void));
        box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--tone) 32%, transparent);
        color: var(--ink-dim);
        white-space: nowrap;
        font-size: var(--fs-xs);
        transition:
            background-color var(--t-mid) var(--ease),
            box-shadow var(--t-mid) var(--ease);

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
        width: 6px;
        height: 6px;
        border-radius: 50%;
        background: var(--tone);
        transition: background-color var(--t-mid) var(--ease);
    }
</style>
