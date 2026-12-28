<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import { RadioGroup } from 'bits-ui'
    import { PALETTES } from '$lib/palettes'

    interface Props {
        /** The id of the palette in use. */
        value: string
        'aria-label': string
        /** Called with the id of the palette the user chose. */
        onValueChange: (value: string) => void
    }

    let { value, 'aria-label': ariaLabel, onValueChange }: Props = $props()
</script>

<RadioGroup.Root bind:value={() => value, onValueChange} aria-label={ariaLabel} class="lt-palettes">
    {#each PALETTES as palette (palette.id)}
        <RadioGroup.Item value={palette.id} class="lt-palette">
            {#snippet children({ checked })}
                <!-- Drawn with the palette's own tokens, so it shows what choosing it gives -->
                <span class="preview" data-palette={palette.id} aria-hidden="true">
                    <span class="panel">
                        <span class="line title"></span>
                        <span class="line"></span>

                        <span class="row">
                            <span class="dots">
                                <span class="dot ok"></span>
                                <span class="dot info"></span>
                                <span class="dot warn"></span>
                                <span class="dot bad"></span>
                            </span>

                            <span class="accent moon"></span>
                            <span class="accent star"></span>
                        </span>
                    </span>
                </span>

                <span class="name">
                    {palette.name}

                    {#if checked}
                        <Check size="1em" aria-hidden="true" />
                    {/if}
                </span>
            {/snippet}
        </RadioGroup.Item>
    {/each}
</RadioGroup.Root>

<style>
    :global(.lt-palettes) {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr));
        gap: var(--s-3);
    }

    :global(.lt-palette) {
        display: grid;
        gap: var(--s-2);
        padding: var(--s-2);
        border: 0;
        border-radius: var(--r-control);
        background: transparent;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        text-align: left;
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease);

        &:hover {
            background: var(--twilight);
            color: var(--ink);
        }

        &[data-state='checked'] {
            background: var(--moon-soft);
            color: var(--moon);
        }
    }

    /* The outline keeps a preview apart from a card of nearly its own colour */
    .preview {
        display: block;
        padding: var(--s-3) var(--s-3) 0;
        overflow: hidden;
        border-radius: 6px;
        background: var(--night);
        box-shadow: inset 0 0 0 1px var(--twilight-hi);
    }

    .panel {
        display: grid;
        gap: var(--s-2);
        padding: var(--s-3);
        border-radius: 6px 6px 0 0;
        background: var(--dusk);
        box-shadow: inset 0 0 0 1px var(--twilight);
    }

    .line {
        width: 75%;
        height: 4px;
        border-radius: var(--r-pill);
        background: var(--ink-faint);

        &.title {
            width: 45%;
            background: var(--ink);
        }
    }

    .row {
        display: flex;
        align-items: center;
        gap: var(--s-1);
        margin-top: var(--s-1);
    }

    .dots {
        display: flex;
        flex: 1;
        gap: var(--s-1);
    }

    .dot {
        width: 6px;
        height: 6px;
        border-radius: 50%;

        &.ok {
            background: var(--ok);
        }

        &.info {
            background: var(--info);
        }

        &.warn {
            background: var(--warn);
        }

        &.bad {
            background: var(--bad);
        }
    }

    .accent {
        width: 20px;
        height: 10px;
        border-radius: 3px;

        &.moon {
            background: var(--moon);
        }

        &.star {
            background: var(--star);
        }
    }

    .name {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-2);
        padding-inline: var(--s-1);
    }
</style>
