<script lang="ts">
    import { ToggleGroup } from 'bits-ui'
    import { glide } from './glide'

    interface Props {
        value: string
        options: { value: string; label: string; disabled?: boolean }[]
        disabled?: boolean
        /** `lg` goes with `Button`'s, on the screens whose text is as large. */
        size?: 'md' | 'lg'
        'aria-label'?: string
    }

    let { value = $bindable(), options, disabled = false, size = 'md', 'aria-label': label }: Props = $props()
</script>

<!-- A single-choice group cannot be cleared: pressing the selected segment keeps it -->
<ToggleGroup.Root
    type="single"
    bind:value={() => value, v => v && (value = v)}
    aria-label={label}
    {disabled}
    class={['lt-segmented', size === 'lg' && 'lt-segmented-lg']}
    {@attach glide("[data-state='on']")}
>
    {#each options as option (option.value)}
        <ToggleGroup.Item value={option.value} disabled={option.disabled} class="lt-segment">{option.label}</ToggleGroup.Item>
    {/each}
</ToggleGroup.Root>

<style>
    :global(.lt-segmented) {
        --glide-r: var(--r-pill);

        display: inline-flex;
        gap: var(--s-1);
        padding: var(--s-1);
        border-radius: var(--r-pill);
        background: var(--void);
        transition: opacity var(--t-quick) var(--ease);

        &[data-disabled] {
            opacity: 0.4;
        }
    }

    :global(.lt-segmented-lg .lt-segment) {
        padding: var(--s-2) var(--s-6);
        font-size: var(--fs-lg);
    }

    :global(.lt-segment) {
        padding: var(--s-1) var(--s-4);
        border: 0;
        border-radius: var(--r-pill);
        background: transparent;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        transition: color var(--t-mid) var(--ease);

        &:hover {
            color: var(--ink);
        }

        &[data-disabled] {
            cursor: default;
        }

        /* The mark behind it slides (`glide`) */
        &[data-state='on'] {
            color: var(--moon);
        }
    }
</style>
