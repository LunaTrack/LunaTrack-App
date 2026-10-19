<script lang="ts">
    import { Dialog } from 'bits-ui'
    import type { Snippet } from 'svelte'

    interface Props {
        open: boolean
        title: string
        children?: Snippet
        actions?: Snippet
    }

    let { open = $bindable(), title, children, actions }: Props = $props()
</script>

<Dialog.Root bind:open>
    <Dialog.Portal>
        <Dialog.Overlay class="lt-overlay" />

        <Dialog.Content class="lt-dialog">
            <Dialog.Title class="lt-dialog-title">{title}</Dialog.Title>

            {#if children}
                <div class="lt-dialog-body">{@render children()}</div>
            {/if}

            {#if actions}
                <div class="lt-dialog-actions">{@render actions()}</div>
            {/if}
        </Dialog.Content>
    </Dialog.Portal>
</Dialog.Root>

<style>
    :global(.lt-overlay) {
        position: fixed;
        inset: 0;
        z-index: 40;
        background: rgb(5 4 14 / 0.6);
        backdrop-filter: blur(2px);

        &[data-state='open'] {
            animation: fade-in 140ms var(--ease);
        }

        &[data-state='closed'] {
            animation: fade-out 140ms var(--ease) forwards;
        }
    }

    :global(.lt-dialog) {
        position: fixed;
        z-index: 41;
        top: 50%;
        left: 50%;
        translate: -50% -50%;
        width: min(28rem, calc(100vw - 2 * var(--s-6)));
        display: grid;
        gap: var(--s-4);
        padding: var(--s-6);
        border-radius: var(--r-panel);
        background: var(--dusk);
        box-shadow: var(--lift);

        &[data-state='open'] {
            animation: pop-in 140ms var(--ease);
        }

        &[data-state='closed'] {
            animation: pop-out 140ms var(--ease) forwards;
        }
    }

    :global(.lt-dialog-title) {
        margin: 0;
        font-family: var(--font-display);
        font-size: var(--fs-xl);
        font-weight: 500;
        letter-spacing: -0.02em;
        line-height: 1.15;
    }

    :global(.lt-dialog-body) {
        color: var(--ink-dim);
    }

    :global(.lt-dialog-actions) {
        display: flex;
        justify-content: flex-end;
        gap: var(--s-2);
    }

    @keyframes fade-in {
        from {
            opacity: 0;
        }
    }

    @keyframes fade-out {
        to {
            opacity: 0;
        }
    }

    @keyframes pop-in {
        from {
            opacity: 0;
            scale: 0.98;
        }
    }

    @keyframes pop-out {
        to {
            opacity: 0;
            scale: 0.98;
        }
    }
</style>
