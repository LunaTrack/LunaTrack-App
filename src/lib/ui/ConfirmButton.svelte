<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        /** Text of the resting button. */
        label: string
        /** Text while the button waits for a second click. */
        confirmLabel: string
        /** Leading icon, shown in both states. */
        icon?: Snippet
        disabled?: boolean
        /** Called on the second click, within `timeoutMs` of the first. */
        onConfirm: () => void
        /** How long the button waits for the second click before it relaxes. */
        timeoutMs?: number
    }

    let { label, confirmLabel, icon, disabled = false, onConfirm, timeoutMs = 3000 }: Props = $props()

    let armed = $state(false)

    // The armed state ends by itself, so a forgotten click never leaves a loaded button behind.
    $effect(() => {
        if (!armed) return

        const timer = setTimeout(() => (armed = false), timeoutMs)

        return () => clearTimeout(timer)
    })

    function click() {
        if (!armed) {
            armed = true

            return
        }

        armed = false
        onConfirm()
    }

    function onkeydown(event: KeyboardEvent) {
        if (event.key === 'Escape' && armed) {
            event.stopPropagation()
            armed = false
        }
    }
</script>

<!-- Both labels share one grid cell, so the button keeps the width of the longer one and the labels crossfade -->
<button type="button" class="confirm" class:armed {disabled} onclick={click} onblur={() => (armed = false)} {onkeydown}>
    <span class="label" class:shown={!armed} aria-hidden={armed}>
        {@render icon?.()}
        {label}
    </span>

    <span class="label" class:shown={armed} aria-hidden={!armed}>
        {@render icon?.()}
        {confirmLabel}
    </span>
</button>

<style>
    .confirm {
        display: inline-grid;
        padding: var(--s-1) var(--s-3);
        border: 0;
        border-radius: var(--r-control);
        background: transparent;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        font-weight: 500;
        white-space: nowrap;
        transition:
            background-color 150ms var(--ease),
            color 150ms var(--ease);

        &:hover:not(:disabled) {
            background: var(--twilight);
            color: var(--ink);
        }

        /* Warn tone: the next click does something that cannot be taken back */
        &.armed {
            background: color-mix(in oklab, var(--warn) 16%, transparent);
            color: var(--warn);
        }

        &:disabled {
            opacity: 0.4;
            cursor: default;
        }
    }

    .label {
        display: inline-flex;
        grid-area: 1 / 1;
        align-items: center;
        justify-content: center;
        gap: var(--s-2);
        opacity: 0;
        transition: opacity 150ms var(--ease);

        &.shown {
            opacity: 1;
        }
    }
</style>
