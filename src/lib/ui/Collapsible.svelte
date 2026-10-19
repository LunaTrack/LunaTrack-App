<script lang="ts">
    import ChevronRight from '@lucide/svelte/icons/chevron-right'
    import { Collapsible } from 'bits-ui'
    import type { Snippet } from 'svelte'

    interface Props {
        open?: boolean
        /** The always visible part, next to the chevron. */
        title: Snippet
        children: Snippet
    }

    let { open = $bindable(false), title, children }: Props = $props()
</script>

<Collapsible.Root bind:open>
    <Collapsible.Trigger class="lt-collapsible-trigger">
        <ChevronRight size="1em" class="chevron" aria-hidden="true" />
        {@render title()}
    </Collapsible.Trigger>

    <Collapsible.Content class="lt-collapsible-content">
        {@render children()}
    </Collapsible.Content>
</Collapsible.Root>

<style>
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
