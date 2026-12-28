<script lang="ts">
    import Info from '@lucide/svelte/icons/info'
    import TriangleAlert from '@lucide/svelte/icons/triangle-alert'
    import X from '@lucide/svelte/icons/x'
    import { flip } from 'svelte/animate'
    import { fade } from 'svelte/transition'
    import { MID_MS, motionMs, QUICK_MS } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { toasts } from '$lib/state/toast.svelte'
    import IconButton from './IconButton.svelte'
</script>

<!-- Sits in the corner of the nearest positioned ancestor -->
<div class="toaster" aria-live="polite">
    {#each toasts.items as toast (toast.id)}
        <!-- News must stay readable while the tutorial darkens the page -->
        <div
            class="toast {toast.tone}"
            role={toast.tone === 'error' ? 'alert' : 'status'}
            data-tour-lit
            onpointerenter={() => toasts.hold(toast.id)}
            onpointerleave={() => toasts.release(toast.id)}
            animate:flip={{ duration: motionMs(MID_MS) }}
            out:fade={{ duration: motionMs(QUICK_MS) }}
        >
            {#if toast.tone === 'error'}
                <TriangleAlert class="icon" size="1.15em" aria-hidden="true" />
            {:else}
                <Info class="icon" size="1.15em" aria-hidden="true" />
            {/if}

            <p class="message">{toast.message}</p>

            <IconButton size="sm" aria-label={m.toast_dismiss()} onclick={() => toasts.dismiss(toast.id)}>
                <X size="1em" aria-hidden="true" />
            </IconButton>
        </div>
    {/each}
</div>

<style>
    /* Above the page, below dialogs (40) */
    .toaster {
        position: absolute;
        right: var(--s-4);
        /* Clear of the tutorial's row of icons, which a narrow window has under them */
        bottom: calc(var(--s-4) + var(--tour-room));
        z-index: 30;
        display: flex;
        flex-direction: column;
        gap: var(--s-2);
        width: 280px;
        max-width: calc(100% - 2 * var(--s-4));
        /* The empty strip must not block the page underneath; only the toasts take the pointer */
        pointer-events: none;
    }

    .toast {
        display: flex;
        align-items: flex-start;
        gap: var(--s-3);
        padding: var(--s-2) var(--s-2) var(--s-2) var(--s-3);
        border-radius: var(--r-control);
        background: var(--twilight-hi);
        box-shadow: var(--lift);
        pointer-events: auto;
        /* Reduced motion zeroes the duration globally, so the toast then simply appears */
        animation: toast-in 320ms var(--ease);

        &.info :global(.icon) {
            color: var(--info);
        }

        &.error :global(.icon) {
            color: var(--bad);
        }
    }

    /* Aligns the icon and the message with the first line of text, which the 28 px button centres in its own box */
    .toast :global(.icon) {
        flex: none;
        margin-top: 0.4em;
    }

    .message {
        flex: 1;
        min-width: 0;
        padding-block: var(--s-1);
        font-size: var(--fs-sm);
        overflow-wrap: anywhere;
    }

    @keyframes toast-in {
        from {
            opacity: 0;
            translate: 0 var(--s-4);
        }
    }
</style>
