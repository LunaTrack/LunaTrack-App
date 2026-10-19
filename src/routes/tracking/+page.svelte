<script lang="ts">
    import Page from '$lib/components/shell/Page.svelte'
    import CameraCard from '$lib/components/tracking/CameraCard.svelte'
    import CapturePanel from '$lib/components/tracking/CapturePanel.svelte'
    import { m } from '$lib/paraglide/messages'

    // Camera streams 0 to 2 in head order
    const cameras = [() => m.tracking_left_eye(), () => m.tracking_right_eye(), () => m.tracking_lower_face()]
</script>

<Page>
    <div class="grid">
        {#each cameras as title, stream (stream)}
            <CameraCard {stream} title={title()} />
        {/each}

        <CapturePanel />
    </div>
</Page>

<style>
    .grid {
        display: grid;
        /* Capture narrows before the cameras do, so its controls never leave the screen */
        grid-template-columns: repeat(3, minmax(0, 1fr)) minmax(12rem, 0.8fr);
        gap: var(--s-4);
        align-items: start;
    }
</style>
