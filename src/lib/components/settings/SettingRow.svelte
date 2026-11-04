<script lang="ts">
    import TriangleAlert from '@lucide/svelte/icons/triangle-alert'
    import type { Snippet } from 'svelte'

    interface Props {
        label: string
        hint?: string
        /** A small reading under the control. */
        note?: string
        /** A low-level option: marked, since it can break things an ordinary one cannot. */
        developer?: boolean
        /** The control; receives the id of the label so it can name itself after it. */
        children: Snippet<[{ labelId: string }]>
    }

    let { label, hint, note, developer = false, children }: Props = $props()

    const labelId = $props.id()
</script>

<!-- The wrapper is what the container query asks, so the row follows the width of its parent, not of the window -->
<div class="setting">
    <div class="row">
        <div class="text">
            <p id={labelId} class:developer>
                {#if developer}
                    <TriangleAlert size="1em" aria-hidden="true" />
                {/if}
                {label}
            </p>

            {#if hint}
                <p class="hint">{hint}</p>
            {/if}
        </div>

        <div class="control">
            {@render children({ labelId })}
        </div>
    </div>

    {#if note}
        <p class="note">{note}</p>
    {/if}
</div>

<style>
    .setting {
        container-type: inline-size;
        width: 100%;
    }

    .row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-6);
    }

    .text {
        min-width: 0;
    }

    .developer {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        color: var(--warn);
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .note {
        margin-top: var(--s-1);
        color: var(--ink-dim);
        font-size: var(--fs-xs);
        text-align: right;
    }

    .control {
        display: flex;
        flex: none;
        align-items: center;
        justify-content: flex-end;
        gap: var(--s-3);
    }

    /* A slider has no width of its own, so it gets a fixed column beside the label */
    .row:has(:global(.lt-slider)) .control {
        width: 16rem;
    }

    .row:has(:global(.lt-slider)) .control > :global(*) {
        flex: 1;
        min-width: 0;
    }

    /*
     * In a narrow parent the label keeps the whole line to itself above a wide control. Short controls (switch, stepper,
     * readout) stay on the label's line, which they fit. Which kind a row holds is read off the control itself, so no
     * caller has to say.
     */
    @container (max-width: 420px) {
        .row {
            gap: var(--s-3);
        }

        .row:has(:global(:is(.lt-slider, .lt-segmented, .lt-input, .lt-select-trigger))) {
            flex-direction: column;
            align-items: stretch;
            gap: var(--s-2);

            .control {
                width: 100%;
                justify-content: stretch;
            }

            .control > :global(*) {
                flex: 1;
                width: 100%;
                max-width: none;
                min-width: 0;
            }

            /* A segmented control spans the line with equal segments */
            .control :global(.lt-segmented) {
                display: flex;
            }

            .control :global(.lt-segment) {
                flex: 1;
            }
        }
    }
</style>
