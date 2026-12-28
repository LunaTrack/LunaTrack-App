<script lang="ts">
    import { Tabs } from 'bits-ui'
    import type { Snippet } from 'svelte'
    import { glide } from './glide'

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

    let panel = $state<HTMLElement | null>(null)

    // The panel stays for every tab, and would open the next one as far down as the last one was scrolled
    $effect(() => {
        void value

        if (panel) panel.scrollTop = 0
    })
</script>

<!-- Manual: a dialog that closes gives focus back to its tab, which must not count as choosing it again -->
<Tabs.Root bind:value {onValueChange} activationMode="manual" class="lt-tabs">
    <Tabs.List class="lt-tab-list" aria-label={ariaLabel} {@attach glide("[data-state='active']")}>
        {#each tabs as tab (tab.value)}
            <Tabs.Trigger value={tab.value} disabled={tab.disabled} class="lt-tab">{tab.label}</Tabs.Trigger>
        {/each}
    </Tabs.List>

    <!-- One panel follows the active tab, so only its content is ever built -->
    <Tabs.Content bind:ref={panel} {value} class="lt-tab-panel">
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
        --glide-r: calc(var(--r-control) - 2px);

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
        transition: color var(--t-mid) var(--ease);

        &:hover {
            color: var(--ink);
        }

        &[data-disabled] {
            opacity: 0.4;
            color: var(--ink-dim);
            cursor: default;
        }

        /* The mark behind it slides (`glide`) */
        &[data-state='active'] {
            color: var(--moon);
        }
    }

    :global(.lt-tab-panel) {
        min-width: 0;
        min-height: 0;
    }
</style>
