<script lang="ts">
    import Minus from '@lucide/svelte/icons/minus'
    import Plus from '@lucide/svelte/icons/plus'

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
        /** CSS width of the whole control. By default it is as wide as its widest value; steppers of one list share a width. */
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
        // Rounding to the shown precision keeps button steps free of float drift (0.1 + 0.2).
        const rounded = Number(v.toFixed(decimals))

        return Math.min(max, Math.max(min, rounded))
    }

    function commitDraft() {
        if (draft === null) return

        const text = draft.trim().replace(',', '.')
        draft = null

        // Anything that is not a number is dropped and the old value comes back.
        const parsed = Number(text)
        if (text !== '' && Number.isFinite(parsed)) onCommit(clamp(parsed))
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

<div class="stepper" class:disabled style:width>
    <button type="button" aria-label={decreaseLabel} disabled={disabled || value <= min} onclick={() => nudge(-1)}>
        <Minus size="1em" aria-hidden="true" />
    </button>

    <label class="field">
        <input
            class="num"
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
    /* Button, value, button: the buttons keep their size and the value takes the rest, so rows of steppers line up */
    .stepper {
        display: inline-grid;
        grid-template-columns: 2.5rem minmax(0, 1fr) 2.5rem;
        align-items: stretch;
        overflow: hidden;
        background: var(--void);
        border-radius: var(--r-control);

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
        gap: 0.25em;
        padding: var(--s-1) var(--s-2);
        cursor: text;
    }

    input {
        padding: var(--s-1) 0;
        border: 0;
        background: transparent;
        text-align: right;
        outline: none;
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
