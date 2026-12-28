<script lang="ts">
    import type { Snippet } from 'svelte'
    import type { HTMLButtonAttributes } from 'svelte/elements'

    interface Props extends Omit<HTMLButtonAttributes, 'children' | 'aria-label'> {
        /** What the button does; spoken, and shown as the tooltip. */
        'aria-label': string
        /** The icon. */
        children: Snippet
        /** 28 px or 36 px square. */
        size?: 'sm' | 'md'
        shape?: 'square' | 'round'
        /** `quiet` shows only the icon until hovered, `soft` rests on a filled tile. */
        variant?: 'quiet' | 'soft'
        /** `bad` colours the icon for a destructive act. */
        tone?: 'neutral' | 'bad'
        /** Shows a spinner and ignores clicks while an action runs. */
        busy?: boolean
    }

    let {
        'aria-label': ariaLabel,
        children,
        size = 'md',
        shape = 'square',
        variant = 'quiet',
        tone = 'neutral',
        busy = false,
        type = 'button',
        ...rest
    }: Props = $props()
</script>

<!-- `off` is the caller's own disabled state; busy alone never dims the button -->
<button
    {type}
    class="lt-icon-button {size} {shape} {variant} {tone}"
    class:off={rest.disabled}
    aria-label={ariaLabel}
    title={ariaLabel}
    aria-busy={busy}
    {...rest}
    disabled={rest.disabled || busy}
>
    <!-- The icon keeps its place while busy, so the button never changes size -->
    <span class="content" class:hidden={busy}>
        {@render children()}
    </span>

    {#if busy}
        <span class="spinner" aria-hidden="true"></span>
    {/if}
</button>

<style>
    .lt-icon-button {
        position: relative;
        display: inline-grid;
        flex: none;
        place-items: center;
        padding: 0;
        border: 0;
        border-radius: var(--r-control);
        color: var(--ink-dim);
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease),
            opacity var(--t-quick) var(--ease),
            scale var(--t-quick) var(--ease);

        &.sm {
            width: 28px;
            height: 28px;
            font-size: var(--fs-md);
        }

        &.md {
            width: 36px;
            height: 36px;
            font-size: var(--fs-lg);
        }

        &.round {
            border-radius: 50%;
        }

        &.quiet {
            background: transparent;

            &:hover:not(:disabled) {
                background: var(--twilight);
                color: var(--ink);
            }
        }

        &.soft {
            background: var(--twilight);
            color: var(--ink);

            &:hover:not(:disabled) {
                background: var(--twilight-hi);
            }
        }

        &.bad {
            color: var(--bad);

            &:hover:not(:disabled) {
                color: var(--bad);
            }
        }

        &:active:not(:disabled) {
            scale: 0.92;
        }

        /* A busy button stays at full strength: the spinner already says why it is inert */
        &.off {
            opacity: 0.4;
            cursor: default;
        }

        &[aria-busy='true'] {
            cursor: progress;
        }
    }

    .content {
        display: inline-grid;
        place-items: center;
        transition: opacity var(--t-quick) var(--ease);
    }

    .hidden {
        opacity: 0;
    }

    .spinner {
        position: absolute;
        inset: 0;
        margin: auto;
        width: 1em;
        height: 1em;
        border: 2px solid color-mix(in oklab, currentColor 30%, transparent);
        border-top-color: currentColor;
        border-radius: 50%;
        animation:
            spin 700ms linear infinite,
            lt-fade var(--t-mid) var(--ease);
    }

    @keyframes spin {
        to {
            rotate: 360deg;
        }
    }
</style>
