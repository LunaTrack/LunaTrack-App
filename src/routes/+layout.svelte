<script lang="ts">
    import '../app.css'
    import { onMount } from 'svelte'
    import { onNavigate } from '$app/navigation'
    import LookAroundOverlay from '$lib/components/calibration/LookAroundOverlay.svelte'
    import Dock from '$lib/components/shell/Dock.svelte'
    import Splash from '$lib/components/shell/Splash.svelte'
    import TitleBar from '$lib/components/shell/TitleBar.svelte'
    import { installDevMock } from '$lib/mock'
    import { reducedMotion } from '$lib/motion'
    import { calibration } from '$lib/state/calibration.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { startup } from '$lib/state/startup.svelte'

    let { children } = $props()

    // Tab changes crossfade through the View Transitions API
    onNavigate(navigation => {
        if (!document.startViewTransition || reducedMotion()) return

        return new Promise(resolve => {
            document.startViewTransition(async () => {
                resolve()
                await navigation.complete
            })
        })
    })

    onMount(() => {
        let disposed = false

        // In a plain browser the dev mock must be in place before the first command is sent.
        installDevMock().then(() => {
            if (!disposed) startup.start()
        })

        return () => {
            disposed = true
            startup.dispose()
        }
    })
</script>

<!-- Messages are not reactive, so a language change rebuilds the whole body -->
{#if startup.done}
    {#key settings.value.locale}
        <!-- The look-around overlay takes over the whole window, so everything behind it is inert -->
        <div class="shell" inert={calibration.job?.kind === 'lookAround'}>
            <TitleBar />

            <main>
                {@render children()}
            </main>

            <Dock />
        </div>

        <LookAroundOverlay />
    {/key}
{/if}

<Splash />

<style>
    .shell {
        display: grid;
        grid-template-rows: var(--header-h) minmax(0, 1fr);
        height: 100vh;
    }

    /* Pages scroll inside this region, so the header and dock never move */
    main {
        overflow-y: auto;
        view-transition-name: page;
    }
</style>
