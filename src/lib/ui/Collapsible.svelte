<script lang="ts">
    import ChevronRight from '@lucide/svelte/icons/chevron-right'
    import { Collapsible } from 'bits-ui'
    import type { Snippet } from 'svelte'

    interface Props {
        open?: boolean
        /** Where the chevron sits: before the title, or at the end of the row. */
        chevron?: 'start' | 'end'
        /** The always visible part, next to the chevron. */
        title: Snippet
        /** Controls at the end of the heading row, outside the toggle so they can be clicked on their own. */
        aside?: Snippet
        children: Snippet
    }

    let { open = $bindable(false), chevron = 'start', title, aside, children }: Props = $props()
</script>

<Collapsible.Root bind:open>
    <div class="head">
        <Collapsible.Trigger class={chevron === 'end' ? 'lt-collapsible-trigger end' : 'lt-collapsible-trigger'}>
            <ChevronRight size="1em" class="chevron" aria-hidden="true" />
            {@render title()}
        </Collapsible.Trigger>

        {@render aside?.()}
    </div>

    <Collapsible.Content class="lt-collapsible-content">
        {@render children()}
    </Collapsible.Content>
</Collapsible.Root>

<style>
    .head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
    }

    :global(.lt-collapsible-trigger) {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        padding: var(--s-1) 0;
        border: 0;
        background: transparent;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        transition: color var(--t-quick) var(--ease);

        &:hover {
            color: var(--ink);
        }

        &.end {
            flex: 1;
            flex-direction: row-reverse;
            justify-content: space-between;
        }

        & :global(.chevron) {
            transition: rotate var(--t-mid) var(--ease);
        }

        &[data-state='open'] :global(.chevron) {
            rotate: 90deg;
        }
    }

    :global(.lt-collapsible-content) {
        padding-top: var(--s-2);
    }
</style>
