<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import ChevronDown from '@lucide/svelte/icons/chevron-down'
    import { Select } from 'bits-ui'
    import type { Attachment } from 'svelte/attachments'

    interface Props {
        /** The value of the chosen option. */
        value: string
        options: { value: string; label: string; disabled?: boolean }[]
        disabled?: boolean
        'aria-label': string
        /** Shown while no option matches `value`. */
        placeholder?: string
        /** Called with the value of the option the user chose. */
        onValueChange?: (value: string) => void
        /** An attachment goes to the button that opens the list. */
        [attachment: symbol]: Attachment | false | undefined
    }

    let {
        value = $bindable(),
        options,
        disabled = false,
        'aria-label': ariaLabel,
        placeholder = '',
        onValueChange,
        ...rest
    }: Props = $props()

    const selected = $derived(options.find(option => option.value === value))
</script>

<Select.Root type="single" bind:value items={options} {disabled} {onValueChange}>
    <Select.Trigger {...rest} class="lt-select-trigger" aria-label={ariaLabel}>
        <span class="lt-select-value" class:placeholder={!selected}>{selected?.label ?? placeholder}</span>
        <ChevronDown size="1em" aria-hidden="true" />
    </Select.Trigger>

    <Select.Portal>
        <Select.Content class="lt-select-content" align="start" sideOffset={4}>
            {#each options as option (option.value)}
                <Select.Item value={option.value} label={option.label} disabled={option.disabled} class="lt-select-item">
                    {#snippet children({ selected: chosen })}
                        <span class="lt-select-label">{option.label}</span>

                        {#if chosen}
                            <Check size="1em" aria-hidden="true" />
                        {/if}
                    {/snippet}
                </Select.Item>
            {/each}
        </Select.Content>
    </Select.Portal>
</Select.Root>

<style>
    /* The look of the menu trigger, with the label pushed against the chevron so a column of selects lines up */
    :global(.lt-select-trigger) {
        display: inline-flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-2);
        max-width: 100%;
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

    :global(.lt-select-value) {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;

        &.placeholder {
            color: var(--ink-faint);
        }
    }

    /* A floating surface, so it carries the one level of depth */
    :global(.lt-select-content) {
        z-index: 50;
        display: grid;
        min-width: max(10rem, var(--bits-select-anchor-width, 0px));
        max-height: min(20rem, var(--bits-select-content-available-height, 20rem));
        padding: var(--s-1);
        overflow-y: auto;
        border-radius: var(--r-control);
        background: var(--dusk);
        box-shadow: var(--lift);
    }

    :global(.lt-select-item) {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
        padding: var(--s-2) var(--s-3);
        border-radius: var(--r-control);
        color: var(--ink);
        font-size: var(--fs-sm);
        cursor: pointer;
        outline: none;
        transition: background-color var(--t-quick) var(--ease);

        &[data-selected] {
            background: var(--moon-soft);
            color: var(--moon);
        }

        &[data-highlighted] {
            background: var(--twilight);
        }

        &[data-disabled] {
            opacity: 0.4;
            cursor: default;
        }
    }
</style>
