<script lang="ts">
    import Crop from '@lucide/svelte/icons/crop'
    import ScanEye from '@lucide/svelte/icons/scan-eye'
    import { CP } from '$lib/components/settings/params'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { cameraTiming } from '$lib/state/cameraTiming.svelte'
    import { captureOf } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'
    import { FACE_STREAM } from '$lib/state/frames.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { cameraWarning, leftOutHint, leftOutLabel } from '$lib/state/status'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Badge, IconButton } from '$lib/ui'
    import CameraView from './CameraView.svelte'
    import CropPopup from './CropPopup.svelte'
    import FlipButtons from './FlipButtons.svelte'
    import LedButton from './LedButton.svelte'

    interface Props {
        /** Camera 0 to 2. */
        stream: number
        title: string
        /** Whether the settings panel is showing this camera. */
        selected: boolean
        onSelect: () => void
    }

    let { stream, title, selected, onSelect }: Props = $props()

    const stats = $derived(client.stats?.streams[stream] ?? null)
    const warning = $derived(cameraWarning(stats, client.session))
    const connected = $derived(captureOf(client.session) !== null)
    const margin = $derived(connected && cameraTiming.has(stream))

    let roiOpen = $state(false)

    // The popup stays on the page until it has faded out. Counted, since each opening starts with fresh values.
    let popup = $state(false)
    let openings = $state(0)

    function openCrop() {
        openings += 1
        popup = true
        roiOpen = true
    }

    // Only the eye cameras have a model that places points.
    const hasLandmarks = $derived(stream !== FACE_STREAM)
    const showLandmarks = $derived(settings.value.showLandmarks)

    // The tutorial goes on from the brightness once the LED is on
    $effect(() => {
        if (roiOpen) tutorial.noteLed(Number(config.capture.value(CP.LED_DUTY, stream) ?? 0) > 0)
    })
</script>

<!--
    The whole tile selects, but only the title is the control: a stretched ::after on its button covers the tile, so the
    Crop button inside can stay a real button of its own instead of sitting inside another one.
-->
<article class="tile" class:selected>
    <header>
        <h2>
            <button type="button" class="select" aria-pressed={selected} onclick={onSelect}>{title}</button>
        </h2>

        <!-- The badge has no title of its own; the wrapper carries the explanation -->
        {#if warning !== null}
            <span class="why" title={leftOutHint(warning)}>
                <Badge tone="warn">{leftOutLabel(warning)}</Badge>
            </span>
        {:else if margin}
            <span class="why" title={m.tracking_timing_margin_hint()}>
                <Badge tone="warn">{m.tracking_timing_margin()}</Badge>
            </span>
        {/if}
    </header>

    <CameraView {stream} label={title} />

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

    <div class="toolbar">
        <IconButton
            size="md"
            variant="quiet"
            aria-label={m.config_crop()}
            disabled={!connected}
            onclick={openCrop}
            {@attach tourTarget(`crop${stream}`)}
        >
            {#snippet children()}
                <Crop size="1em" aria-hidden="true" />
            {/snippet}
        </IconButton>

        <FlipButtons camera={stream} disabled={!connected} />
        <LedButton camera={stream} disabled={!connected} />

        {#if hasLandmarks}
            <!-- One setting for both eyes: the outline is either wanted on the previews or not -->
            <IconButton
                size="md"
                aria-label={m.tracking_show_landmarks()}
                aria-pressed={showLandmarks}
                variant={showLandmarks ? 'soft' : 'quiet'}
                onclick={() => void settings.update({ showLandmarks: !showLandmarks })}
            >
                {#snippet children()}
                    <ScanEye size="1em" aria-hidden="true" />
                {/snippet}
            </IconButton>
        {/if}
    </div>

    {#if popup}
        {#key openings}
            <CropPopup
                camera={stream}
                {title}
                bind:open={roiOpen}
                onsaved={() => tutorial.noteCrop(stream)}
                onclosed={() => (popup = false)}
            />
        {/key}
    {/if}
</article>

<style>
    .tile {
        position: relative;
        display: grid;
        align-content: start;
        gap: var(--s-3);
        padding: var(--s-3);
        border-radius: var(--r-panel);
        background: var(--dusk);
        transition: background-color var(--t-quick) var(--ease);

        &.selected {
            background: var(--moon-soft);
        }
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
        font-family: var(--font-body);
        font-size: var(--fs-md);
        letter-spacing: 0;
    }

    .select {
        padding: 0;
        border: 0;
        background: transparent;
        color: var(--ink);
        font-weight: 500;
        white-space: nowrap;
        cursor: pointer;
        transition: color var(--t-quick) var(--ease);

        /* The tile is the click target; the ring goes around all of it */
        &::after {
            content: '';
            position: absolute;
            inset: 0;
            border-radius: var(--r-panel);
        }

        &:focus-visible {
            outline: none;
        }

        &:focus-visible::after {
            outline: 2px solid var(--moon);
            outline-offset: 2px;
        }
    }

    .tile.selected .select {
        color: var(--moon);
    }

    /* Above the stretched title, which would otherwise take the hover and hide the explanation */
    .why {
        position: relative;
        z-index: 1;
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

    /* Above the stretched title, so a click lands on the toolbar and not on the tile. Icons only, and they wrap, so a
       narrow tile never pushes them out of it */
    .toolbar {
        position: relative;
        z-index: 1;
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2);
    }
</style>
