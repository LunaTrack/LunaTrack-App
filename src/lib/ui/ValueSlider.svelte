<script lang="ts">
    import { numberField } from './field'
    import { clampTo, snapTyped } from './numeric'
    import Slider from './Slider.svelte'

    interface Props {
        value: number
        min: number
        max: number
        step?: number
        /** Digits after the decimal point when shown and typed. */
        decimals?: number
        /** Unit shown after the number, such as "%"; set apart from it by a gap. */
        suffix?: string
        disabled?: boolean
        'aria-label': string
        /** The value as the field shows it. Defaults to the plain number at `decimals`. */
        format?: (value: number) => string
        /** Reads what was typed back into a value, the inverse of `format`; null when it is not one. */
        parse?: (text: string) => number | null
        /** Called with the value on every step of a drag. */
        onInput?: (value: number) => void
        /** Called with the final value: the end of a drag, Enter, or leaving the field. */
        onCommit: (value: number) => void
    }

    let {
        value,
        min,
        max,
        step = 1,
        decimals = 0,
        suffix = '',
        disabled = false,
        'aria-label': ariaLabel,
        format,
        parse,
        onInput,
        onCommit
    }: Props = $props()

    // The value under the thumb while it is dragged, so the field follows even when the owner applies changes late
    let live = $state<number | null>(null)

    // What the user is typing; only shown while the field has focus, so outside changes still appear.
    let draft = $state<string | null>(null)

    const current = $derived(live ?? value)

    function text(v: number): string {
        return format ? format(v) : v.toFixed(decimals)
    }

    const shown = $derived(draft ?? text(current))

    // Wide enough for the longest value, so the field never shifts while dragging.
    const width = $derived(`${Math.max(text(min).length, text(max).length) + 1}ch`)

    // Callers may still pass a leading space; the gap between number and unit is the layout's job.
    const unit = $derived(suffix.trim())

    function commitDraft() {
        if (draft === null) return

        const next = snapTyped(draft, { min, max, step, decimals }, parse)
        draft = null

        // An unparseable draft reverts, and so does one that lands on the value already held
        if (next !== null && next !== value) onCommit(next)
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key === 'Enter') {
            commitDraft()
            ;(event.currentTarget as HTMLInputElement).blur()
        } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
            // As in the stepper's field; Shift steps by ten
            event.preventDefault()
            draft = null

            const by = (event.key === 'ArrowUp' ? step : -step) * (event.shiftKey ? 10 : 1)
            const next = clampTo(value + by, min, max, decimals)

            if (next !== value) onCommit(next)
        }
    }
</script>

<div class="value-slider">
    <div class="track">
        <Slider
            bind:value={() => current, next => ((live = next as number), onInput?.(next as number))}
            {min}
            {max}
            {step}
            {disabled}
            format={text}
            aria-label={ariaLabel}
            onValueCommit={next => {
                // A drag that moved has already reached the owner through onInput, which may have updated `value`
                // by now, so it is `live`, not `value`, that tells whether the gesture changed anything
                const moved = live !== null
                live = null

                if (moved || next !== value) onCommit(next as number)
            }}
        />
    </div>

    <label class="field" class:disabled>
        <input
            class="num"
            style:width
            type="text"
            inputmode="decimal"
            aria-label={ariaLabel}
            {disabled}
            value={shown}
            oninput={event => (draft = event.currentTarget.value)}
            onblur={commitDraft}
            {onkeydown}
            {@attach numberField(() => (draft = null))}
        />
        {#if unit}<span class="suffix" aria-hidden="true">{unit}</span>{/if}
    </label>
</div>

<style>
    /* The slider takes what the field leaves, so the pair fits a narrow column */
    .value-slider {
        display: flex;
        align-items: center;
        gap: var(--s-3);
        min-width: 0;
    }

    .track {
        flex: 1;
        min-width: 0;
    }

    /* Number and unit sit together, right-aligned; the gap is a real gap, not a space that collapses */
    .field {
        display: flex;
        flex: none;
        align-items: baseline;
        justify-content: flex-end;
        gap: 0.25em;
        padding: var(--s-1) var(--s-2);
        border-radius: var(--r-control);
        background: var(--void);
        cursor: text;

        &.disabled {
            opacity: 0.4;
            cursor: default;
        }

        /* The whole field shows focus, not the bare input */
        &:has(input:focus-visible) {
            outline: 2px solid var(--moon);
            outline-offset: -2px;
        }
    }

    input {
        padding: var(--s-1) 0;
        border: 0;
        background: transparent;
        text-align: right;
        outline: none;
    }

    .suffix {
        color: var(--ink-dim);
    }
</style>
