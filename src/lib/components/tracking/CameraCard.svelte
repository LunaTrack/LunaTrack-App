<script lang="ts">
    import Crop from '@lucide/svelte/icons/crop'
    import Settings from '@lucide/svelte/icons/settings'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { cameraWarning, leftOutLabel } from '$lib/state/status'
    import { captureOf } from '$lib/state/config'
    import { Badge, Button } from '$lib/ui'
    import CameraSettingsPopup from './CameraSettingsPopup.svelte'
    import CameraView from './CameraView.svelte'
    import RoiPopup from './RoiPopup.svelte'

    interface Props {
        /** Camera 0 to 2. */
        stream: number
        title: string
    }

    let { stream, title }: Props = $props()

    const stats = $derived(client.stats?.streams[stream] ?? null)
    const warning = $derived(cameraWarning(stats, client.session))
    const connected = $derived(captureOf(client.session) !== null)

    let settingsOpen = $state(false)
    let roiOpen = $state(false)
</script>

<section class="card">
    <header>
        <h2>{title}</h2>

        {#if warning !== null}
            <Badge tone="warn">{leftOutLabel(warning)}</Badge>
        {/if}
    </header>

    <CameraView {stream} label={title} />

    <div class="buttons">
        <Button variant="secondary" disabled={!connected} onclick={() => (settingsOpen = true)}>
            {#snippet icon()}<Settings size="1em" aria-hidden="true" />{/snippet}
            {m.config_camera_settings()}
        </Button>

        <Button variant="secondary" disabled={!connected} onclick={() => (roiOpen = true)}>
            {#snippet icon()}<Crop size="1em" aria-hidden="true" />{/snippet}
            {m.config_crop()}
        </Button>
    </div>

    <dl>
        <dt>{m.tracking_stat_decoded_fps()}</dt>
        <dd class="num">{stats?.decodeFps.toFixed(1) ?? '-'}</dd>

        <dt>{m.tracking_stat_discarded()}</dt>
        <dd class="num">{stats?.framesDiscarded ?? '-'}</dd>

        {#if settings.value.developerMode}
            <dt>{m.tracking_stat_records()}</dt>
            <dd class="num">{stats?.recordsPerS.toFixed(0) ?? '-'}</dd>

            <dt>{m.tracking_stat_lost_chunks()}</dt>
            <dd class="num">{stats?.chunksLost ?? '-'}</dd>
        {/if}
    </dl>

    <!-- Mounted while open: a popup loads its values and starts its timers when it appears -->
    {#if settingsOpen}
        <CameraSettingsPopup camera={stream} {title} bind:open={settingsOpen} />
    {/if}

    {#if roiOpen}
        <RoiPopup camera={stream} {title} bind:open={roiOpen} />
    {/if}
</section>

<style>
    .card {
        display: grid;
        align-content: start;
        gap: var(--s-3);
        padding: var(--s-4);
        border-radius: var(--r-panel);
        background: var(--dusk);
    }

    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        /* At large text sizes the warning drops below the title instead of squeezing it */
        flex-wrap: wrap;
        gap: var(--s-1) var(--s-3);
    }

    h2 {
        font-size: var(--fs-xl);
        white-space: nowrap;
    }

    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);
    }

    dl {
        display: grid;
        grid-template-columns: 1fr auto;
        gap: var(--s-1) var(--s-4);
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        margin: 0;
        text-align: right;
    }
</style>
