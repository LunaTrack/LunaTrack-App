<script lang="ts">
    import type { Snippet } from 'svelte'
    import type { HTMLButtonAttributes } from 'svelte/elements'

    interface Props extends Omit<HTMLButtonAttributes, 'children'> {
        /** Primary acts (gold), the others are progressively quieter. */
        variant?: 'primary' | 'secondary' | 'quiet' | 'danger'
        /** `lg` is for the tutorial's screens, whose text is as large. */
        size?: 'sm' | 'md' | 'lg'
        /** Shows a spinner and ignores clicks while an action runs. */
        busy?: boolean
        icon?: Snippet
        children?: Snippet
    }

    let { variant = 'secondary', size = 'md', busy = false, icon, children, type = 'button', ...rest }: Props = $props()
</script>

<!-- `off` is the caller's own disabled state; busy alone never dims the button -->
<button
    {type}
    class="lt-button {variant} {size}"
    class:off={rest.disabled}
    aria-busy={busy}
    {...rest}
    disabled={rest.disabled || busy}
>
    <!-- The content keeps its place while busy, so the button never changes width -->
    <span class="content" class:hidden={busy}>
        {@render icon?.()}
        {@render children?.()}
    </span>

    {#if busy}
        <span class="spinner" aria-hidden="true"></span>
    {/if}
</button>

<style>
    .lt-button {
        position: relative;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        gap: var(--s-2);
        border: 0;
        border-radius: var(--r-control);
        font-weight: 500;
        white-space: nowrap;
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease),
            opacity var(--t-quick) var(--ease),
            scale var(--t-quick) var(--ease);

        &.md {
            padding: var(--s-2) var(--s-4);
            font-size: var(--fs-md);
        }

        &.sm {
            padding: var(--s-1) var(--s-3);
            font-size: var(--fs-sm);
        }

        &.lg {
            padding: var(--s-3) var(--s-6);
            font-size: var(--fs-lg);
        }

        &.primary {
            background: var(--star);
            color: var(--star-ink);

            &:hover:not(:disabled) {
                background: color-mix(in oklab, var(--star) 88%, var(--hover-tint));
            }
        }

        &.secondary {
            background: var(--twilight);
            color: var(--ink);

            &:hover:not(:disabled) {
                background: var(--twilight-hi);
            }
        }

        &.quiet {
            background: transparent;
            color: var(--ink-dim);

            &:hover:not(:disabled) {
                background: var(--twilight);
                color: var(--ink);
            }
        }

        &.danger {
            background: color-mix(in oklab, var(--bad) 18%, transparent);
            color: var(--bad);

            &:hover:not(:disabled) {
                background: color-mix(in oklab, var(--bad) 28%, transparent);
            }
        }

        &:active:not(:disabled) {
            scale: 0.97;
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
        display: inline-flex;
        align-items: center;
        gap: var(--s-2);
        transition: opacity var(--t-quick) var(--ease);
    }

    /* Only out of sight, so the button keeps its name for a screen reader */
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
