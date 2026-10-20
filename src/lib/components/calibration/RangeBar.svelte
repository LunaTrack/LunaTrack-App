<script lang="ts">
    import { Slider } from 'bits-ui'
    import type { Domain } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { domainRange } from '$lib/state/calibration'

    interface Props {
        /** Value range of the axis; unit fills from its minimum, signed from the centre. */
        domain: Domain
        /** The two handles; without it the bar is a read-only meter. */
        range?: [number, number]
        /** The live value after the filter (grey) and after the whole pipeline (white). */
        live?: { filtered: number; final: number } | null
        disabled?: boolean
        /** Accessible name of the bar. */
        label: string
        /** Called with the sorted handle values once a drag or key press is over. */
        onCommit?: (range: [number, number]) => void
        /** Spoken text of a value, for example "0.25". */
        format?: (value: number) => string
    }

    let { domain, range, live = null, disabled = false, label, onCommit, format = v => v.toFixed(2) }: Props = $props()

    const STEP = 0.005

    const [min, max] = $derived(domainRange(domain))

    // While a handle is dragged the bar follows the pointer; the parent only hears about the final position.
    let dragged = $state.raw<number[] | null>(null)

    const handles = $derived(dragged ?? range)

    function clamp(v: number): number {
        return Math.min(max, Math.max(min, v))
    }

    /** Position of a value on the track, 0 to 1. */
    function fraction(v: number): number {
        return (clamp(v) - min) / (max - min)
    }

    /** Where a fill starts and how wide it is, as fractions of the track. */
    function span(v: number): { from: number; width: number } {
        const origin = domain === 'signed' ? fraction(0) : 0
        const end = fraction(v)

        return { from: Math.min(origin, end), width: Math.abs(end - origin) }
    }

    const filtered = $derived(live ? span(live.filtered) : null)
    const final = $derived(live ? span(live.final) : null)

    function commit(values: number[]) {
        dragged = null

        const [a, b] = values.map(clamp).sort((x, y) => x - y)
        onCommit?.([a, b])
    }
</script>

{#snippet fills()}
    <!-- The live layers update every frame, so they only use transforms and never transition -->
    <span class="clip" aria-hidden="true">
        {#if domain === 'signed'}<span class="centre"></span>{/if}

        {#if filtered}
            <span class="fill raw" style:--from={filtered.from} style:--width={filtered.width}></span>
        {/if}

        {#if final}
            <span class="fill calib" style:--from={final.from} style:--width={final.width}></span>
        {/if}
    </span>
{/snippet}

<div class="rangebar" class:disabled>
    {#if handles}
        <Slider.Root
            type="multiple"
            bind:value={() => handles, v => (dragged = v)}
            {min}
            {max}
            step={STEP}
            {disabled}
            onValueCommit={commit}
            class="lt-rangebar"
        >
            {#snippet children({ thumbItems })}
                {@render fills()}

                {#each thumbItems as thumb, index (index)}
                    <Slider.Thumb
                        {index}
                        class="lt-rangebar-thumb"
                        aria-label={index === 0 ? m.calib_handle_low({ label }) : m.calib_handle_high({ label })}
                        aria-valuetext={format(thumb.value)}
                    />
                {/each}
            {/snippet}
        </Slider.Root>
    {:else}
        <div
            class="lt-rangebar"
            role="meter"
            aria-label={label}
            aria-valuemin={min}
            aria-valuemax={max}
            aria-valuenow={live ? clamp(live.final) : undefined}
            aria-valuetext={live ? format(live.final) : undefined}
        >
            {@render fills()}
        </div>
    {/if}

    {#if live}
        <span class="readout num" aria-hidden="true">{format(live.final)}</span>
    {/if}
</div>

<style>
    .rangebar {
        --bar-h: 0.75rem;
        --wedge: 0.9rem;

        display: flex;
        align-items: center;
        gap: var(--s-3);
        /* Room for the handles above the track */
        padding-top: calc(var(--wedge) * 0.8);

        &.disabled {
            opacity: 0.4;
        }
    }

    :global(.lt-rangebar) {
        position: relative;
        flex: 1;
        min-width: 0;
        height: var(--bar-h);
        border-radius: var(--r-pill);
        background: var(--void);
        touch-action: none;
    }

    .clip {
        position: absolute;
        inset: 0;
        overflow: hidden;
        border-radius: var(--r-pill);
    }

    .fill {
        position: absolute;
        inset: 0;
        transform-origin: left center;
        translate: calc(var(--from) * 100%) 0;
        scale: var(--width) 1;

        &.raw {
            background: var(--raw);
        }

        /* The final value is a thinner bar on top, centred in the grey one */
        &.calib {
            inset-block: 30%;
            background: var(--calib);
        }
    }

    .centre {
        position: absolute;
        inset-block: 20%;
        left: 50%;
        width: 1px;
        background: var(--ink-faint);
        opacity: 0.6;
    }

    /* A downward wedge standing on the track; bits-ui sets left and the horizontal centring */
    :global(.lt-rangebar-thumb) {
        top: calc(var(--wedge) * -0.8);
        width: var(--wedge);
        height: var(--wedge);
        background: var(--star);
        clip-path: polygon(0 0, 100% 0, 50% 100%);
        transition: scale 120ms var(--ease);

        &:hover,
        &[data-active] {
            scale: 1.15;
        }

        /* A clipped element would lose its outline, so focus is shown by tone */
        &:focus-visible {
            outline: none;
            background: var(--ink);
        }
    }

    .readout {
        flex: none;
        min-width: 3.5ch;
        color: var(--ink-dim);
        font-size: var(--fs-xs);
        text-align: right;
    }
</style>
