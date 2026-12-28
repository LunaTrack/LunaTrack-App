<script lang="ts">
    import { tick } from 'svelte'
    import type { Domain } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { formatRange, formatSigned } from '$lib/state/calibration'
    import { parseRange } from './range-edit'

    interface Props {
        /** The range shown, `[lo, hi]`. */
        value: [number, number]
        /** Value range of the axis; typed values are clamped into it. */
        domain: Domain
        /** What the range is, for the field names, for example "Sensitivity of Position X". */
        label: string
        /** Called with the typed range, ordered and clamped; the backend normalizes it further. */
        onCommit: (range: [number, number]) => void
    }

    let { value, domain, label, onCommit }: Props = $props()

    // The two typed texts while editing; null shows the chip.
    let draft = $state<[string, string] | null>(null)

    let editor = $state<HTMLElement>()
    let first = $state<HTMLInputElement>()

    async function edit() {
        draft = [formatSigned(value[0]), formatSigned(value[1])]

        // The fields exist only after the update, so focus waits for it.
        await tick()
        first?.select()
    }

    function commit() {
        if (!draft) return

        const parsed = parseRange(draft, value, domain)
        draft = null

        // An unchanged range is not an edit, so it does not touch the file or the undo offer.
        if (parsed[0] !== value[0] || parsed[1] !== value[1]) onCommit(parsed)
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key === 'Enter') {
            event.preventDefault()
            commit()
        } else if (event.key === 'Escape') {
            event.preventDefault()
            event.stopPropagation()
            draft = null
        }
    }

    // Moving between the two fields keeps editing; leaving both commits, like the number stepper.
    function onfocusout(event: FocusEvent) {
        if (!editor?.contains(event.relatedTarget as Node | null)) commit()
    }
</script>

{#if draft}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <span class="chip editing num" bind:this={editor} {onkeydown} {onfocusout}>
        <input
            bind:this={first}
            bind:value={draft[0]}
            type="text"
            inputmode="decimal"
            size="5"
            aria-label={m.calib_range_low({ label })}
        />
        <span aria-hidden="true">–</span>
        <input bind:value={draft[1]} type="text" inputmode="decimal" size="5" aria-label={m.calib_range_high({ label })} />
    </span>
{:else}
    <button
        type="button"
        class="chip num"
        title={m.calib_range_edit()}
        aria-label={m.calib_range_edit_label({ label })}
        onclick={edit}
    >
        {formatRange(value)}
    </button>
{/if}

<style>
    /* A quiet chip, so the numbers read as a value and not as part of the name */
    .chip {
        display: inline-flex;
        flex: none;
        align-items: center;
        gap: var(--s-1);
        padding: 0.05rem var(--s-2);
        border: 0;
        border-radius: var(--r-pill);
        background: var(--void);
        color: var(--ink-dim);
        font-size: var(--fs-xs);
        white-space: nowrap;
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease);
    }

    button.chip {
        cursor: text;

        &:hover {
            background: var(--twilight-hi);
            color: var(--ink);
        }
    }

    .editing {
        background: var(--twilight-hi);
        color: var(--ink);
    }

    input {
        width: 5ch;
        padding: 0;
        border: 0;
        background: transparent;
        color: var(--ink);
        font: inherit;
        text-align: center;
        outline: none;
        border-bottom: 1px solid var(--ink-faint);

        &:focus {
            border-bottom-color: var(--star-deep);
        }
    }
</style>
