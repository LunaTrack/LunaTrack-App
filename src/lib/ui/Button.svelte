<script lang="ts">
    import type { Snippet } from 'svelte'
    import type { HTMLButtonAttributes } from 'svelte/elements'

    interface Props extends Omit<HTMLButtonAttributes, 'children'> {
        /** Primary acts (gold), the others are progressively quieter. */
        variant?: 'primary' | 'secondary' | 'quiet' | 'danger'
        size?: 'sm' | 'md'
        /** Shows a spinner and ignores clicks while an action runs. */
        busy?: boolean
        icon?: Snippet
        children?: Snippet
    }

    let { variant = 'secondary', size = 'md', busy = false, icon, children, type = 'button', ...rest }: Props = $props()
</script>

<button {type} class="lt-button {variant} {size}" aria-busy={busy} {...rest} disabled={rest.disabled || busy}>
    {#if busy}
        <span class="spinner" aria-hidden="true"></span>
    {:else if icon}
        {@render icon()}
    {/if}

    {@render children?.()}
</button>

<style>
    .lt-button {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        gap: var(--s-2);
        border: 0;
        border-radius: var(--r-control);
        font-weight: 500;
        white-space: nowrap;
        transition:
            background-color 120ms var(--ease),
            color 120ms var(--ease);

        &.md {
            padding: var(--s-2) var(--s-4);
            font-size: var(--fs-md);
        }

        &.sm {
            padding: var(--s-1) var(--s-3);
            font-size: var(--fs-sm);
        }

        &.primary {
            background: var(--star);
            color: var(--star-ink);

            &:hover:not(:disabled) {
                background: color-mix(in oklab, var(--star) 88%, white);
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
            background: transparent;
            color: var(--bad);

            &:hover:not(:disabled) {
                background: color-mix(in oklab, var(--bad) 14%, transparent);
            }
        }

        &:active:not(:disabled) {
            translate: 0 1px;
        }

        /* A busy button stays at full strength: the spinner already says why it is inert */
        &:disabled:not([aria-busy='true']) {
            opacity: 0.4;
            cursor: default;
        }

        &[aria-busy='true'] {
            cursor: progress;
        }
    }

    .spinner {
        width: 1em;
        height: 1em;
        border: 2px solid color-mix(in oklab, currentColor 30%, transparent);
        border-top-color: currentColor;
        border-radius: 50%;
        animation: spin 700ms linear infinite;
    }

    @keyframes spin {
        to {
            rotate: 360deg;
        }
    }
</style>
