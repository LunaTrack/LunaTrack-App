<script lang="ts">
    import { Slider } from 'bits-ui'

    interface Props {
        /** A single value, or a list of values with one thumb each. */
        type?: 'single' | 'multiple'
        value: number | number[]
        min?: number
        max?: number
        step?: number
        disabled?: boolean
        /** Spoken value of a thumb, for example "1.2 times". */
        format?: (value: number) => string
        onValueCommit?: (value: number | number[]) => void
        'aria-label'?: string
    }

    let {
        type = 'single',
        value = $bindable(),
        min = 0,
        max = 100,
        step = 1,
        disabled = false,
        format,
        onValueCommit,
        'aria-label': label
    }: Props = $props()
</script>

{#snippet parts(thumbValues: number[])}
    <Slider.Range class="lt-slider-range" />

    {#each thumbValues as thumbValue, index (index)}
        <Slider.Thumb {index} class="lt-slider-thumb" aria-label={label} aria-valuetext={format?.(thumbValue)} />
    {/each}
{/snippet}

<!-- bits-ui types the value by `type`, so each mode gets its own root over the one shared bindable -->
{#if type === 'multiple'}
    <Slider.Root
        type="multiple"
        bind:value={() => value as number[], v => (value = v)}
        {min}
        {max}
        {step}
        {disabled}
        onValueCommit={v => onValueCommit?.(v)}
        class="lt-slider"
    >
        {#snippet children({ thumbItems })}
            {@render parts(thumbItems.map(t => t.value))}
        {/snippet}
    </Slider.Root>
{:else}
    <Slider.Root
        type="single"
        bind:value={() => value as number, v => (value = v)}
        {min}
        {max}
        {step}
        {disabled}
        onValueCommit={v => onValueCommit?.(v)}
        class="lt-slider"
    >
        {#snippet children({ thumbItems })}
            {@render parts(thumbItems.map(t => t.value))}
        {/snippet}
    </Slider.Root>
{/if}

<style>
    :global(.lt-slider) {
        --thumb: 14px;

        position: relative;
        display: block;
        width: 100%;
        height: 4px;
        margin-block: var(--s-3);
        border-radius: var(--r-pill);
        background: var(--void);
        touch-action: none;

        &[data-disabled] {
            opacity: 0.4;
        }
    }

    :global(.lt-slider-range) {
        height: 100%;
        border-radius: inherit;
        background: var(--moon);
    }

    /* bits-ui positions the thumb horizontally; vertical centring is ours */
    :global(.lt-slider-thumb) {
        top: calc(50% - var(--thumb) / 2);
        width: var(--thumb);
        height: var(--thumb);
        border-radius: 50%;
        background: var(--ink);
        transition: scale 120ms var(--ease);

        &:hover,
        &[data-active] {
            scale: 1.15;
        }

        &:focus-visible {
            outline: 2px solid var(--moon);
            outline-offset: 3px;
        }
    }
</style>
