<script lang="ts">
    import X from '@lucide/svelte/icons/x'
    import { Dialog } from 'bits-ui'
    import type { Snippet } from 'svelte'
    import { m } from '$lib/paraglide/messages'

    interface Props {
        open: boolean
        title: string
        children?: Snippet
        actions?: Snippet
        /** A wider form with a close button; its body scrolls when it does not fit the window. */
        wide?: boolean
        /** As wide as its content, up to twice `wide` and more, for a form beside a large picture that sizes itself. Implies `wide`. */
        extraWide?: boolean
        /** Over the tutorial and its screens, for what they lead to themselves. */
        top?: boolean
        /** Called once the dialog has faded out, for an owner that takes it off the page. */
        onclosed?: () => void
    }

    let { open = $bindable(), title, children, actions, wide = false, extraWide = false, top = false, onclosed }: Props = $props()

    const roomy = $derived(wide || extraWide)

    /** The tutorial floats over dialogs and leads through them, so a press in it is not one outside the dialog. */
    function keepOpenForTour(event: Event) {
        if (event.target instanceof Element && event.target.closest('[data-tour-layer]')) event.preventDefault()
    }
</script>

<Dialog.Root bind:open onOpenChangeComplete={now => !now && onclosed?.()}>
    <Dialog.Portal>
        <Dialog.Overlay class={['lt-overlay', top && 'lt-overlay-top']} />

        <Dialog.Content
            class={['lt-dialog', roomy && 'lt-dialog-wide', extraWide && 'lt-dialog-extra-wide', top && 'lt-dialog-top']}
            onInteractOutside={keepOpenForTour}
        >
            <Dialog.Title class="lt-dialog-title">{title}</Dialog.Title>

            {#if roomy}
                <Dialog.Close class="lt-dialog-close" aria-label={m.dialog_close()}>
                    <X size="1.1rem" aria-hidden="true" />
                </Dialog.Close>
            {/if}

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
            animation: lt-fade 220ms var(--ease);
        }

        &[data-state='closed'] {
            animation: fade-out 160ms var(--ease) forwards;
        }
    }

    :global(.lt-dialog) {
        position: fixed;
        z-index: 41;
        /* In the middle of what the tutorial's row of icons leaves of the window */
        top: calc((100vh - var(--tour-room)) / 2);
        left: 50%;
        translate: -50% -50%;
        width: min(32rem, calc(100vw - 2 * var(--s-6)));
        display: grid;
        gap: var(--s-4);
        padding: var(--s-6);
        border-radius: var(--r-panel);
        background: var(--dusk);
        box-shadow: var(--lift);

        &[data-state='open'] {
            animation: pop-in 260ms var(--ease);
        }

        &[data-state='closed'] {
            animation: pop-out 160ms var(--ease) forwards;
        }
    }

    /* The tutorial reaches up to 55, and the automatic calibration starts at 60 */
    :global(.lt-overlay-top) {
        z-index: 56;
    }

    :global(.lt-dialog-top) {
        z-index: 57;
    }

    /* Wide enough for the largest crop area at normal text size */
    :global(.lt-dialog-wide) {
        width: min(46rem, calc(100vw - 2 * var(--s-6)));
        max-height: calc(100vh - var(--tour-room) - 2 * var(--s-6));
        grid-template-rows: auto minmax(0, 1fr);
        grid-template-columns: minmax(0, 1fr);

        & :global(.lt-dialog-body) {
            overflow-x: hidden;
            overflow-y: auto;
        }
    }

    /* Fits its content, which sizes itself to the window, up to the window's width */
    :global(.lt-dialog-extra-wide) {
        width: max-content;
        max-width: min(92rem, calc(100vw - 2 * var(--s-6)));
    }

    :global(.lt-dialog-close) {
        position: absolute;
        top: var(--s-4);
        right: var(--s-4);
        display: grid;
        place-items: center;
        width: 2rem;
        height: 2rem;
        border: 0;
        border-radius: var(--r-control);
        background: none;
        color: var(--ink-dim);
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease);

        &:hover {
            background: var(--twilight);
            color: var(--ink);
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
        flex-wrap: wrap;
        justify-content: flex-end;
        gap: var(--s-2);
    }

    @keyframes fade-out {
        to {
            opacity: 0;
        }
    }

    /* Rises into place, like the tutorial's words */
    @keyframes pop-in {
        from {
            opacity: 0;
            scale: 0.98;
            transform: translateY(14px);
        }
    }

    @keyframes pop-out {
        to {
            opacity: 0;
            scale: 0.98;
        }
    }
</style>
