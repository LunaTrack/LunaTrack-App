<script lang="ts">
    import Minus from '@lucide/svelte/icons/minus'
    import Plus from '@lucide/svelte/icons/plus'
    import { numberField } from './field'
    import { repeatWhileHeld } from './hold'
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
        /** Called with the clamped value once it is final: a press, the end of a held one, Enter or leaving the field. */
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

    // Where a held button has got to. It is committed once, on release, since a commit may go to the device or to a file.
    let held = $state<number | null>(null)

    const shown = $derived(draft ?? (held ?? value).toFixed(decimals))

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

    // The click at the end of a held press has nothing left to do
    let wasHeld = false

    let endPress: (() => void) | null = null

    /** Follow a press on a button: held for a while, it steps on until it ends, wherever the pointer is by then. */
    function press(event: PointerEvent, direction: 1 | -1) {
        if (event.button !== 0) return

        endPress?.()
        wasHeld = false

        const listeners = new AbortController()

        const stop = repeatWhileHeld(() => {
            held = clamp((held ?? value) + direction * step)
            wasHeld = true
        })

        endPress = () => {
            stop()
            listeners.abort()
            endPress = null

            const reached = held

            held = null
            if (reached !== null && reached !== value) onCommit(reached)
        }

        for (const type of ['pointerup', 'pointercancel', 'blur']) {
            window.addEventListener(type, () => endPress?.(), { signal: listeners.signal })
        }
    }

    // A press can outlast the control, as when the page changes under it
    $effect(() => () => endPress?.())

    function click(event: MouseEvent, direction: 1 | -1) {
        // The keyboard's clicks have no press before them
        if (event.detail !== 0 && wasHeld) return

        nudge(direction)
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key === 'Enter') {
            commitDraft()
            ;(event.currentTarget as HTMLInputElement).blur()
        } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
            event.preventDefault()
            draft = null
            nudge(event.key === 'ArrowUp' ? 1 : -1)
        }
    }
</script>

<div class="stepper" class:disabled class:sized={width !== undefined} style:width>
    <button
        type="button"
        aria-label={decreaseLabel}
        disabled={disabled || value <= min}
        onpointerdown={event => press(event, -1)}
        onclick={event => click(event, -1)}
    >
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
            {@attach numberField(() => (draft = null))}
        />
        {#if unit}<span class="suffix" aria-hidden="true">{unit}</span>{/if}
    </label>

    <button
        type="button"
        aria-label={increaseLabel}
        disabled={disabled || value >= max}
        onpointerdown={event => press(event, 1)}
        onclick={event => click(event, 1)}
    >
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
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease);

        &:hover:not(:disabled) {
            background: var(--twilight);
            color: var(--ink);
        }

        &:active:not(:disabled) {
            background: var(--twilight-hi);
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
