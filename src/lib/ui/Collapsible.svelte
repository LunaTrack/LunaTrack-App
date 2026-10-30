<script lang="ts">
    import ChevronRight from '@lucide/svelte/icons/chevron-right'
    import { Collapsible } from 'bits-ui'
    import type { Snippet } from 'svelte'

    interface Props {
        open?: boolean
        /** The always visible part, next to the chevron. */
        title: Snippet
        /** Controls at the end of the heading row, outside the toggle so they can be clicked on their own. */
        aside?: Snippet
        children: Snippet
    }

    let { open = $bindable(false), title, aside, children }: Props = $props()
</script>

<Collapsible.Root bind:open>
    <div class="head">
        <Collapsible.Trigger class="lt-collapsible-trigger">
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

        &:hover {
            color: var(--ink);
        }

        & :global(.chevron) {
            transition: rotate 120ms var(--ease);
        }

        &[data-state='open'] :global(.chevron) {
            rotate: 90deg;
        }
    }

    :global(.lt-collapsible-content) {
        padding-top: var(--s-2);
    }
</style>
