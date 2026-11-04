<script lang="ts">
    import Minus from '@lucide/svelte/icons/minus'
    import Plus from '@lucide/svelte/icons/plus'
    import { clampTo, parseNumber } from './numeric'

    interface Props {
        value: number
        min: number
        max: number
        /** Change per button press. */
        step: number
        /** Digits after the decimal point when shown and typed. */
        decimals?: number
        /** Unit shown after the number, such as "%"; set apart from it by a gap. */
        suffix?: string
        /** CSS width of the whole control. By default it is a fixed 36 + 72 + 36 px grid, so steppers of one list line up. */
        width?: string
        disabled?: boolean
        'aria-label': string
        decreaseLabel: string
        increaseLabel: string
        /** Called with the clamped value once it is final: a button press, Enter or leaving the field. */
        onCommit: (value: number) => void
    }

    let {
        value,
        min,
        max,
        step,
        decimals = 0,
        suffix = '',
        width,
        disabled = false,
        'aria-label': ariaLabel,
        decreaseLabel,
        increaseLabel,
        onCommit
    }: Props = $props()

    // What the user is typing; only shown while the field has focus, so outside changes still appear.
    let draft = $state<string | null>(null)

    const shown = $derived(draft ?? value.toFixed(decimals))

    // Wide enough for the longest value, so the control never resizes while stepping.
    const digits = $derived(`${Math.max(min.toFixed(decimals).length, max.toFixed(decimals).length)}ch`)

    // Callers may still pass a leading space; the gap between number and unit is the layout's job.
    const unit = $derived(suffix.trim())

    function clamp(v: number): number {
        return clampTo(v, min, max, decimals)
    }

    function commitDraft() {
        if (draft === null) return

        const parsed = parseNumber(draft)
        draft = null

        // Anything that is not a number is dropped and the old value comes back.
        if (parsed !== null) onCommit(clamp(parsed))
    }

    function nudge(direction: 1 | -1) {
        onCommit(clamp(value + direction * step))
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key === 'Enter') {
            commitDraft()
            ;(event.currentTarget as HTMLInputElement).blur()
        } else if (event.key === 'Escape') {
            draft = null
            ;(event.currentTarget as HTMLInputElement).blur()
        } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
            event.preventDefault()
            draft = null
            nudge(event.key === 'ArrowUp' ? 1 : -1)
        }
    }
</script>

<div class="stepper" class:disabled class:sized={width !== undefined} style:width>
    <button type="button" aria-label={decreaseLabel} disabled={disabled || value <= min} onclick={() => nudge(-1)}>
        <Minus size="1em" aria-hidden="true" />
    </button>

    <label class="field">
        <input
            class="num"
            class:alone={!unit}
            style:width={digits}
            type="text"
            inputmode="decimal"
            aria-label={ariaLabel}
            {disabled}
            value={shown}
            oninput={event => (draft = event.currentTarget.value)}
            onblur={commitDraft}
            {onkeydown}
        />
        {#if unit}<span class="suffix" aria-hidden="true">{unit}</span>{/if}
    </label>

    <button type="button" aria-label={increaseLabel} disabled={disabled || value >= max} onclick={() => nudge(1)}>
        <Plus size="1em" aria-hidden="true" />
    </button>
</div>

<style>
    /* Button, value, button: 36, 72 and 36 px, so rows of steppers line up. Only a value too long for 72 px widens its field. */
    .stepper {
        display: inline-grid;
        grid-template-columns: 36px minmax(72px, auto) 36px;
        align-items: stretch;
        overflow: hidden;
        background: var(--void);
        border-radius: var(--r-control);

        /* A caller-set width gives the field whatever the buttons leave */
        &.sized {
            grid-template-columns: 36px minmax(0, 1fr) 36px;
        }

        &.disabled {
            opacity: 0.4;
        }
    }

    /* The buttons are flush with the edge and square: the rounded outline of the control clips their hover tint */
    button {
        display: grid;
        place-items: center;
        padding: 0;
        border: 0;
        border-radius: 0;
        background: transparent;
        color: var(--ink-dim);
        transition:
            background-color 120ms var(--ease),
            color 120ms var(--ease);

        &:hover:not(:disabled) {
            background: var(--twilight);
            color: var(--ink);
        }

        &:disabled {
            opacity: 0.4;
            cursor: default;
        }

        /* An outside outline would be clipped by the control */
        &:focus-visible {
            outline-offset: -2px;
        }
    }

    /* Number and unit sit together in the middle; the gap is a real gap, not a space that collapses */
    .field {
        display: flex;
        align-items: baseline;
        justify-content: center;
        gap: 0.2em;
        padding: var(--s-1);
        cursor: text;
    }

    input {
        padding: var(--s-1) 0;
        border: 0;
        background: transparent;
        text-align: right;
        outline: none;

        /* The field's width follows the range, so right-aligned numbers of different ranges would not share a column */
        &.alone {
            text-align: center;
        }
    }

    /* The whole field shows focus, not the bare input */
    .field:has(input:focus-visible) {
        outline: 2px solid var(--moon);
        outline-offset: -2px;
    }

    .suffix {
        color: var(--ink-dim);
    }
</style>
