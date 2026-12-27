<script lang="ts">
    import '../app.css'
    import { onMount } from 'svelte'
    import { onNavigate } from '$app/navigation'
    import AutoCalibrateOverlay from '$lib/components/calibration/AutoCalibrateOverlay.svelte'
    import Rail from '$lib/components/shell/Rail.svelte'
    import Splash from '$lib/components/shell/Splash.svelte'
    import TitleBar from '$lib/components/shell/TitleBar.svelte'
    import UpdateResultDialog from '$lib/components/shell/UpdateResultDialog.svelte'
    import DeviceSetup from '$lib/components/tutorial/DeviceSetup.svelte'
    import StopDialog from '$lib/components/tutorial/StopDialog.svelte'
    import TutorialWindow from '$lib/components/tutorial/TutorialWindow.svelte'
    import { installDevMock } from '$lib/mock'
    import { reducedMotion } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { startup } from '$lib/state/startup.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { SplitPane, Toaster } from '$lib/ui'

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
        <!-- The automatic calibration overlay takes over the whole window, so everything behind it is inert -->
        <div class="shell" inert={calibration.job !== null && calibration.job.kind !== 'recenter'}>
            <TitleBar />

            <!-- The setup guide covers everything but the title strip, so the window can still be moved -->
            <div class="body" inert={tutorial.settingUp}>
                <SplitPane
                    id="rail"
                    defaultSize={184}
                    min={148}
                    max={280}
                    collapseAt={108}
                    collapsedSize={64}
                    label={m.rail_resize()}
                >
                    {#snippet pane({ collapsed })}
                        <Rail {collapsed} />
                    {/snippet}

                    <!-- Positioned, so the toasts and the tutorial stay in their corner while the page scrolls -->
                    <div class="content">
                        <main>
                            {@render children()}
                        </main>

                        {#if tutorial.running && !tutorial.settingUp}
                            <TutorialWindow />
                        {/if}

                        <Toaster above={tutorial.running && tutorial.corner === 'bottom-right' ? tutorial.height : 0} />
                    </div>
                </SplitPane>
            </div>

            {#if tutorial.settingUp}
                <DeviceSetup />
            {/if}
        </div>

        <AutoCalibrateOverlay />

        <UpdateResultDialog />

        <StopDialog />
    {/key}
{/if}

<Splash />

<style>
    .shell {
        display: grid;
        grid-template-rows: var(--header-h) minmax(0, 1fr);
        height: 100vh;
    }

    .body {
        min-height: 0;
    }

    .content {
        position: relative;
        height: 100%;
    }

    /* Pages scroll inside this region, so the title strip, the rail and the toasts never move */
    main {
        height: 100%;
        overflow-y: auto;
        view-transition-name: page;
    }
</style>
