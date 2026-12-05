<script lang="ts">
    import { clampTo, parseNumber } from '$lib/ui/numeric'

    interface Props {
        label: string
        value: number
        min: number
        max: number
        /** Digits after the decimal point when shown and typed. */
        decimals?: number
        /** Called with the clamped value once it is final: Enter, leaving the field, or an arrow key. */
        onCommit: (value: number) => void
    }

    let { label, value, min, max, decimals = 0, onCommit }: Props = $props()

    const id = $props.id()

    // What the user is typing; only shown while the field is being typed in, so changes from elsewhere still appear.
    let draft = $state<string | null>(null)

    const shown = $derived(draft ?? value.toFixed(decimals))

    function commitDraft() {
        if (draft === null) return

        const parsed = parseNumber(draft)
        draft = null

        // Anything that is not a number is dropped and the old value comes back.
        if (parsed !== null) onCommit(clampTo(parsed, min, max, decimals))
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key === 'Enter') {
            commitDraft()
            ;(event.currentTarget as HTMLInputElement).blur()
        } else if (event.key === 'Escape') {
            draft = null
            ;(event.currentTarget as HTMLInputElement).blur()
        } else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
            // Arrow keys step at once, without waiting for a commit; Shift steps by ten
            event.preventDefault()
            draft = null

            const step = event.shiftKey ? 10 : 1
            onCommit(clampTo(value + (event.key === 'ArrowUp' ? step : -step), min, max, decimals))
        }
    }
</script>

<div class="field">
    <label class="label" for={id}>{label}</label>
    <input
        {id}
        class="num"
        type="text"
        inputmode="decimal"
        value={shown}
        oninput={event => (draft = event.currentTarget.value)}
        onblur={commitDraft}
        {onkeydown}
    />
</div>

<style>
    .field {
        display: grid;
        gap: var(--s-1);
        min-width: 0;
    }

    .label {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    input {
        box-sizing: border-box;
        width: 100%;
        height: 32px;
        padding: 0 var(--s-2);
        border: 1px solid var(--twilight-hi);
        border-radius: var(--r-control);
        background: var(--void);
        color: var(--ink);
        font-size: var(--fs-sm);
        font-variant-numeric: tabular-nums;
        text-align: right;
        outline: none;

        &:focus-visible {
            border-color: var(--moon);
        }
    }
</style>
