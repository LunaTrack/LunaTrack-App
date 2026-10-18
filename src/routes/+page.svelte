<script lang="ts">
    import { onMount } from 'svelte'
    import { listenClientEvents } from '$lib/api/events'
    import { subscribeFrames, unsubscribeFrames } from '$lib/api/frames'
    import CameraView from '$lib/components/CameraView.svelte'
    import DevicesPanel from '$lib/components/DevicesPanel.svelte'
    import DevSimPanel from '$lib/components/DevSimPanel.svelte'
    import LogPanel from '$lib/components/LogPanel.svelte'
    import SessionPanel from '$lib/components/SessionPanel.svelte'
    import StartupBanner from '$lib/components/StartupBanner.svelte'
    import StatsPanel from '$lib/components/StatsPanel.svelte'
    import { app } from '$lib/state/app.svelte'
    import { client } from '$lib/state/client.svelte'
    import { pushFrame, startRateTimer, STREAM_COUNT } from '$lib/state/frames.svelte'

    const streams = Array.from({ length: STREAM_COUNT }, (_, i) => i)

    let loadError = $state<string | null>(null)
    let refreshing = $state(false)

    /** Re-read the snapshots; events are not replayed, so this also recovers from a missed event. */
    async function refresh() {
        refreshing = true

        const errors = await Promise.all([client.refresh(), app.loadNetworkInfo()])
        loadError = errors.find(e => e !== null) ?? null

        refreshing = false
    }

    onMount(() => {
        let disposed = false
        let unlisten: (() => void) | undefined
        let subscribed = false
        const stopTimer = startRateTimer()

        const init = async () => {
            // Build info first: it is the only command that works when the client did not start.
            const buildError = await app.loadBuildInfo()
            if (buildError !== null) {
                loadError = buildError

                return
            }
            if (app.startupError !== null) return

            // Listen before reading snapshots so no event falls into the gap.
            const off = await listenClientEvents(event => client.handle(event))
            if (disposed) {
                off()

                return
            }
            unlisten = off

            await refresh()

            // The page may have been torn down while the snapshots loaded.
            if (disposed) return
            await subscribeFrames(pushFrame)
            subscribed = true
        }

        init().catch(error => {
            loadError = error instanceof Error ? error.message : String(error)
        })

        return () => {
            disposed = true
            unlisten?.()
            stopTimer()

            // Best effort: the backend also forgets a channel whose webview is gone.
            if (subscribed) unsubscribeFrames().catch(() => {})
        }
    })
</script>

<main>
    <h1>facial_v2</h1>

    <StartupBanner />

    {#if loadError}
        <p role="alert">Error: {loadError}</p>
    {/if}

    {#if app.buildInfo}
        <p>Version {app.buildInfo.version}</p>
    {/if}

    {#if app.startupError === null}
        <p><button type="button" disabled={refreshing} onclick={refresh}>Refresh</button></p>

        <DevicesPanel />
        <SessionPanel />
        <DevSimPanel />

        <section>
            <h2>Cameras</h2>
            <div class="cameras">
                {#each streams as stream (stream)}
                    <CameraView {stream} />
                {/each}
            </div>
        </section>

        <StatsPanel />
        <LogPanel />
    {/if}
</main>

<style>
    .cameras {
        display: flex;
        gap: 1em;
        flex-wrap: wrap;
    }
</style>
