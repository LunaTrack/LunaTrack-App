<script lang="ts">
    import Copy from '@lucide/svelte/icons/copy'
    import Minus from '@lucide/svelte/icons/minus'
    import Square from '@lucide/svelte/icons/square'
    import X from '@lucide/svelte/icons/x'
    import { getCurrentWindow } from '@tauri-apps/api/window'
    import { onMount } from 'svelte'
    import { page } from '$app/state'
    import { m } from '$lib/paraglide/messages'
    import { navItemFor } from './nav'
    import StatusPill from './StatusPill.svelte'

    const appWindow = getCurrentWindow()

    const title = $derived(navItemFor(page.url.pathname)?.label() ?? m.app_name())

    // The Devices page shows the same information in full
    const showPill = $derived(page.url.pathname !== '/devices')

    let maximized = $state(false)

    onMount(() => {
        let disposed = false
        let unlisten: (() => void) | undefined

        const sync = async () => {
            maximized = await appWindow.isMaximized()
        }

        sync()

        // Maximizing, restoring and snapping all resize the window
        appWindow.onResized(sync).then(off => {
            if (disposed) off()
            else unlisten = off
        })

        return () => {
            disposed = true
            unlisten?.()
        }
    })
</script>

<!-- Only the element itself drags, so every non-button child carries the attribute too -->
<header data-tauri-drag-region>
    <img class="logo" src="/logo/LunaColoredFlat.svg" alt="" data-tauri-drag-region />
    <h1 data-tauri-drag-region>{title}</h1>

    <div class="gap" data-tauri-drag-region></div>

    {#if showPill}
        <StatusPill />
    {/if}

    <div class="window-buttons">
        <button type="button" aria-label={m.window_minimize()} onclick={() => appWindow.minimize()}>
            <Minus size="1.1em" />
        </button>

        <button
            type="button"
            aria-label={maximized ? m.window_restore() : m.window_maximize()}
            onclick={() => appWindow.toggleMaximize()}
        >
            {#if maximized}
                <Copy size="1em" />
            {:else}
                <Square size="1em" />
            {/if}
        </button>

        <button type="button" class="close" aria-label={m.window_close()} onclick={() => appWindow.close()}>
            <X size="1.1em" />
        </button>
    </div>
</header>

<style>
    header {
        display: flex;
        align-items: center;
        gap: var(--s-4);
        height: var(--header-h);
        padding-left: var(--gutter);
    }

    .logo {
        height: 2.6rem;
        /* The mark sits low in its square; this lines its middle up with the title's */
        margin-top: -0.2rem;
    }

    h1 {
        font-size: var(--fs-3xl);
        font-weight: 500;
        letter-spacing: -0.02em;
        white-space: nowrap;
    }

    .gap {
        flex: 1;
        align-self: stretch;
    }

    /* Caption buttons keep the usual Windows size in the top corner, whatever the header height */
    .window-buttons {
        display: flex;
        align-self: flex-start;
        margin-left: var(--s-2);
    }

    button {
        display: grid;
        place-items: center;
        width: 46px;
        height: 36px;
        padding: 0;
        border: 0;
        background: transparent;
        color: var(--ink-dim);
        transition:
            background-color 120ms var(--ease),
            color 120ms var(--ease);

        &:hover {
            background: var(--twilight);
            color: var(--ink);
        }

        &.close:hover {
            background: var(--bad);
            color: var(--night);
        }
    }
</style>
