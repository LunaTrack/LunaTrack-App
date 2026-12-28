<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import type { Snippet } from 'svelte'

    interface Props {
        /** Text of the resting button; with `compact` it is the tooltip and the accessible name. */
        label: string
        /** Text while the button waits for a second click. */
        confirmLabel: string
        /** Leading icon of the resting button. */
        icon?: Snippet
        /** Icon only: a square button whose icon turns into a check while it waits. */
        compact?: boolean
        /** The size of the buttons it stands beside. */
        size?: 'sm' | 'md'
        disabled?: boolean
        /** Called on the second click, within `timeoutMs` of the first. */
        onConfirm: () => void
        /** How long the button waits for the second click before it relaxes. */
        timeoutMs?: number
    }

    let {
        label,
        confirmLabel,
        icon,
        compact = false,
        size = 'sm',
        disabled = false,
        onConfirm,
        timeoutMs = 3000
    }: Props = $props()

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

    // Caught on its way down: Svelte's own handlers run at the document, next to those of a dialog around the button
    function onkeydowncapture(event: KeyboardEvent) {
        if (event.key === 'Escape' && armed) {
            event.stopPropagation()
            armed = false
        }
    }
</script>

<!-- Both states share one grid cell, so the button keeps the size of the larger one and the states crossfade -->
<button
    type="button"
    class="confirm"
    class:armed
    class:compact
    class:md={size === 'md'}
    {disabled}
    title={compact ? (armed ? confirmLabel : label) : undefined}
    aria-label={compact ? (armed ? confirmLabel : label) : undefined}
    onclick={click}
    onblur={() => (armed = false)}
    {onkeydowncapture}
>
    <span class="state" class:shown={!armed} aria-hidden={compact || armed}>
        {@render icon?.()}
        {#if !compact}{label}{/if}
    </span>

    <span class="state" class:shown={armed} aria-hidden={compact || !armed}>
        {#if compact}
            <Check size="1em" aria-hidden="true" />
        {:else}
            {@render icon?.()}
            {confirmLabel}
        {/if}
    </span>
</button>

<style>
    .confirm {
        display: inline-grid;
        padding: var(--s-1) var(--s-3);
        border: 0;
        border-radius: var(--r-control);
        background: var(--twilight);
        color: var(--ink);
        font-size: var(--fs-sm);
        font-weight: 500;
        white-space: nowrap;
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease),
            opacity var(--t-quick) var(--ease),
            scale var(--t-quick) var(--ease);

        &:hover:not(:disabled) {
            background: var(--twilight-hi);
        }

        &:active:not(:disabled) {
            scale: 0.97;
        }

        &.md {
            padding: var(--s-2) var(--s-4);
            font-size: var(--fs-md);
        }

        /* Warn tone: the next click does something that cannot be taken back. Hover only deepens it. */
        &.armed,
        &.armed:hover:not(:disabled) {
            background: color-mix(in oklab, var(--warn) 16%, transparent);
            color: var(--warn);
        }

        &.armed:hover:not(:disabled) {
            background: color-mix(in oklab, var(--warn) 26%, transparent);
        }

        /* A square that never changes size, so the row around it stays put */
        &.compact {
            place-items: center;
            width: 2rem;
            height: 2rem;
            padding: 0;
        }

        &.compact.md {
            width: 36px;
            height: 36px;
            font-size: var(--fs-lg);
        }

        /* An icon among other controls, which rests without a background */
        &.compact:not(.armed) {
            background: transparent;
            color: var(--ink-dim);

            &:hover:not(:disabled) {
                background: var(--twilight);
                color: var(--ink);
            }
        }

        &:disabled {
            opacity: 0.4;
            cursor: default;
        }
    }

    .state {
        display: inline-flex;
        grid-area: 1 / 1;
        align-items: center;
        justify-content: center;
        gap: var(--s-2);
        opacity: 0;
        transition:
            opacity 180ms var(--ease),
            scale 180ms var(--ease);

        &:not(.shown) {
            scale: 0.8;
        }

        &.shown {
            opacity: 1;
        }
    }
</style>
