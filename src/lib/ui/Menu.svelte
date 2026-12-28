<script lang="ts">
    import ChevronDown from '@lucide/svelte/icons/chevron-down'
    import { DropdownMenu } from 'bits-ui'

    interface Props {
        /** Text of the trigger button. */
        label: string
        options: { value: string; label: string }[]
        disabled?: boolean
        /** Called with the value of the chosen option. */
        onSelect: (value: string) => void
    }

    let { label, options, disabled = false, onSelect }: Props = $props()
</script>

<DropdownMenu.Root>
    <DropdownMenu.Trigger {disabled} class="lt-menu-trigger">
        {label}
        <ChevronDown size="1em" aria-hidden="true" />
    </DropdownMenu.Trigger>

    <DropdownMenu.Portal>
        <DropdownMenu.Content class="lt-menu" align="start" sideOffset={4}>
            {#each options as option (option.value)}
                <DropdownMenu.Item class="lt-menu-item" onSelect={() => onSelect(option.value)}>
                    {option.label}
                </DropdownMenu.Item>
            {/each}
        </DropdownMenu.Content>
    </DropdownMenu.Portal>
</DropdownMenu.Root>

<style>
    :global(.lt-menu-trigger) {
        display: inline-flex;
        align-items: center;
        gap: var(--s-2);
        padding: var(--s-1) var(--s-3);
        border: 0;
        border-radius: var(--r-control);
        background: var(--twilight);
        color: var(--ink);
        font-size: var(--fs-sm);
        transition: background-color var(--t-quick) var(--ease);

        &:hover {
            background: var(--twilight-hi);
        }

        &[data-disabled] {
            background: var(--twilight);
            opacity: 0.4;
            cursor: default;
        }
    }

    /* A floating surface, so it carries the one level of depth */
    :global(.lt-menu) {
        z-index: 50;
        display: grid;
        min-width: 10rem;
        padding: var(--s-1);
        border-radius: var(--r-control);
        background: var(--dusk);
        box-shadow: var(--lift);
    }

    :global(.lt-menu-item) {
        padding: var(--s-2) var(--s-3);
        border-radius: var(--r-control);
        color: var(--ink);
        font-size: var(--fs-sm);
        cursor: pointer;
        outline: none;
        transition: background-color var(--t-quick) var(--ease);

        &[data-highlighted] {
            background: var(--twilight);
        }
    }
</style>
