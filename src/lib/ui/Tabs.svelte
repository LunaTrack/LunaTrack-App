<script lang="ts">
    import { Tabs } from 'bits-ui'
    import type { Snippet } from 'svelte'

    interface Props {
        /** The value of the active tab. */
        value: string
        tabs: { value: string; label: string; disabled?: boolean }[]
        'aria-label': string
        onValueChange?: (value: string) => void
        /** The active panel; receives the value of the active tab and is rendered once. */
        children: Snippet<[string]>
    }

    let { value = $bindable(), tabs, 'aria-label': ariaLabel, onValueChange, children }: Props = $props()
</script>

<!-- Manual: a dialog that closes gives focus back to its tab, which must not count as choosing it again -->
<Tabs.Root bind:value {onValueChange} activationMode="manual" class="lt-tabs">
    <Tabs.List class="lt-tab-list" aria-label={ariaLabel}>
        {#each tabs as tab (tab.value)}
            <Tabs.Trigger value={tab.value} disabled={tab.disabled} class="lt-tab">{tab.label}</Tabs.Trigger>
        {/each}
    </Tabs.List>

    <!-- One panel follows the active tab, so only its content is ever built -->
    <Tabs.Content {value} class="lt-tab-panel">
        {@render children(value)}
    </Tabs.Content>
</Tabs.Root>

<style>
    :global(.lt-tabs) {
        display: grid;
        grid-template-rows: auto minmax(0, 1fr);
        gap: var(--s-4);
        min-width: 0;
        min-height: 0;
    }

    /* A tray like the segmented control's, but wrapping when the tabs outgrow the pane */
    :global(.lt-tab-list) {
        display: flex;
        flex-wrap: wrap;
        gap: 2px;
        justify-self: start;
        max-width: 100%;
        padding: 3px;
        border-radius: var(--r-control);
        background: var(--dusk);
    }

    :global(.lt-tab) {
        padding: 7px 14px;
        border: 0;
        border-radius: calc(var(--r-control) - 2px);
        background: transparent;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        transition:
            background-color 120ms var(--ease),
            color 120ms var(--ease);

        &:hover {
            color: var(--ink);
        }

        &[data-disabled] {
            opacity: 0.4;
            color: var(--ink-dim);
            cursor: default;
        }

        &[data-state='active'] {
            background: var(--moon-soft);
            color: var(--moon);
        }
    }

    :global(.lt-tab-panel) {
        min-width: 0;
        min-height: 0;
    }
</style>
