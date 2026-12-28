<script lang="ts">
    import CameraTile from '$lib/components/tracking/CameraTile.svelte'
    import CaptureBar from '$lib/components/tracking/CaptureBar.svelte'
    import RecordingBar from '$lib/components/tracking/RecordingBar.svelte'
    import SettingsPanel from '$lib/components/tracking/SettingsPanel.svelte'
    import { m } from '$lib/paraglide/messages'
    import { place } from '$lib/state/place.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { SplitPane } from '$lib/ui'

    // Camera streams 0 to 2 in head order
    const cameras = $derived([m.tracking_left_eye(), m.tracking_right_eye(), m.tracking_lower_face()])

    let panel = $state<SettingsPanel>()
</script>

<SplitPane id="tracking.panel" side="end" defaultSize={360} min={360} max={520} label={m.tracking_panel_resize()}>
    {#snippet pane()}
        <!-- The tiles and the panel's switch both change the camera -->
        <SettingsPanel bind:this={panel} bind:selected={place.camera} titles={cameras} />
    {/snippet}

    <div class="main arrive">
        <h1>{m.nav_tracking()}</h1>

        <div class="tiles">
            {#each cameras as title, stream (stream)}
                <CameraTile {stream} {title} selected={place.camera === stream} onSelect={() => panel?.choose(stream)} />
            {/each}
        </div>

        <CaptureBar />

        <!-- Recording and replay are for tuning the trackers, so only developers see them -->
        {#if settings.value.developerMode}
            <RecordingBar titles={cameras} />
        {/if}
    </div>
</SplitPane>

<style>
    /* The page scrolls here, beside the panel, which scrolls on its own */
    .main {
        display: flex;
        flex-direction: column;
        gap: var(--s-4);
        height: 100%;
        padding: var(--s-5) var(--s-5) var(--s-6) var(--s-6);
        overflow-y: auto;
    }

    h1 {
        font-size: var(--fs-xl);
    }

    .tiles {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
        gap: var(--s-3);
    }
</style>
