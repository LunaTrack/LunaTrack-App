<script lang="ts">
    import '../app.css'
    import { onMount } from 'svelte'
    import { onNavigate } from '$app/navigation'
    import AutoCalibrateOverlay from '$lib/components/calibration/AutoCalibrateOverlay.svelte'
    import AppUpdateDialog from '$lib/components/shell/AppUpdateDialog.svelte'
    import FirstRun from '$lib/components/shell/FirstRun.svelte'
    import GuideDialog from '$lib/components/shell/GuideDialog.svelte'
    import Rail from '$lib/components/shell/Rail.svelte'
    import Splash from '$lib/components/shell/Splash.svelte'
    import TitleBar from '$lib/components/shell/TitleBar.svelte'
    import UpdateResultDialog from '$lib/components/shell/UpdateResultDialog.svelte'
    import DeviceSetup from '$lib/components/tutorial/DeviceSetup.svelte'
    import StepRow from '$lib/components/tutorial/StepRow.svelte'
    import StepScreen from '$lib/components/tutorial/StepScreen.svelte'
    import TourHighlight from '$lib/components/tutorial/TourHighlight.svelte'
    import { installDevMock } from '$lib/mock'
    import { arrived, reducedMotion } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { firstRun } from '$lib/state/firstRun.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { startup } from '$lib/state/startup.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { SplitPane, Toaster } from '$lib/ui'

    let { children } = $props()

    // The newest crossfade; an older one that was cut short does not end the change
    let current: ViewTransition | null = null

    // A page change is being drawn, or its parts are still settling
    let turning = $state(false)

    // Tab changes crossfade through the View Transitions API
    onNavigate(navigation => {
        if (!document.startViewTransition || reducedMotion()) return

        // Behind a screen of the tutorial nobody would see it
        if (tutorial.settingUp || tutorial.opening !== null) return

        // The tutorial's highlight waits until the new page stands, or the crossfade would move it there from the old one
        turning = true

        return new Promise(resolve => {
            const transition = document.startViewTransition(async () => {
                resolve()

                // Rejects when a newer navigation takes over, which has a transition of its own
                await navigation.complete.catch(() => {})
            })

            current = transition

            transition.ready.catch(() => {})
            transition.finished.finally(async () => {
                await arrived()

                if (current === transition) turning = false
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

            <!-- What covers the app leaves out the title strip, so the window can still be moved -->
            <div class="body" inert={firstRun.open || tutorial.settingUp || tutorial.opening !== null}>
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

                    <!-- Positioned, so the toasts stay in their corner while the page scrolls -->
                    <div class="content">
                        <main>
                            {@render children()}
                        </main>

                        <Toaster />
                    </div>
                </SplitPane>
            </div>

            {#if tutorial.settingUp && !firstRun.open}
                <DeviceSetup />
            {/if}
        </div>

        <AutoCalibrateOverlay />

        <UpdateResultDialog />

        <AppUpdateDialog />

        <!-- Outside the shell, which they make inert in part, and which a calibration makes inert as a whole -->
        {#if !firstRun.open}
            <TourHighlight {turning} />

            {#if tutorial.running && !tutorial.settingUp}
                <StepRow />
            {/if}

            <StepScreen />
        {/if}

        <GuideDialog />
    {/key}

    <!-- Reads its own texts anew, so choosing a language on it does not rebuild it -->
    {#if firstRun.open}
        <FirstRun />
    {/if}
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
        /* The tutorial's row of icons floats over the bottom of the window */
        padding-bottom: var(--tour-room);
        overflow-y: auto;
        view-transition-name: page;
    }
</style>
