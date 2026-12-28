<script lang="ts">
    import Copy from '@lucide/svelte/icons/copy'
    import Minus from '@lucide/svelte/icons/minus'
    import Square from '@lucide/svelte/icons/square'
    import X from '@lucide/svelte/icons/x'
    import { getCurrentWindow } from '@tauri-apps/api/window'
    import { onMount } from 'svelte'
    import { logoOf, paletteOf } from '$lib/palettes'
    import { m } from '$lib/paraglide/messages'
    import { settings } from '$lib/state/settings.svelte'
    import VersionCapsule from './VersionCapsule.svelte'

    const appWindow = getCurrentWindow()

    let maximized = $state(false)

    const logo = $derived(logoOf(paletteOf(settings.value.palette)))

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
    <img class="logo" src={logo} alt="" data-tauri-drag-region />
    <h1 data-tauri-drag-region>{m.app_name()}</h1>

    <VersionCapsule />

    <div class="gap" data-tauri-drag-region></div>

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
        gap: var(--s-2);
        height: var(--header-h);
        padding-left: var(--s-3);
        background: var(--void);
    }

    .logo {
        height: 20px;
    }

    /* Gmarket Sans reserves extra room below its letters, so centring its line box leaves them high; trimming the box to the capitals centres the letters themselves */
    h1 {
        font-size: var(--fs-md);
        font-weight: 700;
        line-height: 1;
        text-box: trim-both cap alphabetic;
        white-space: nowrap;
    }

    .gap {
        flex: 1;
        align-self: stretch;
    }

    .window-buttons {
        display: flex;
        align-self: stretch;
    }

    /* The buttons fill the strip, whatever its height */
    button {
        display: grid;
        place-items: center;
        width: 46px;
        height: 100%;
        padding: 0;
        border: 0;
        background: transparent;
        color: var(--ink-dim);
        transition:
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease);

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
