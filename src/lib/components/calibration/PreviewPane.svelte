<script module lang="ts">
    /** Height of the heading row, which is also what is left of the pane when it is collapsed. */
    export const PREVIEW_HEADING_PX = 40

    /** Size the pane returns to when it is expanded from its heading. */
    export const PREVIEW_DEFAULT_PX = 200

    /** Id under which the pane's size is remembered. */
    export const PREVIEW_PANE_ID = 'calibration.preview'
</script>

<script lang="ts">
    import ChevronDown from '@lucide/svelte/icons/chevron-down'
    import ChevronUp from '@lucide/svelte/icons/chevron-up'
    import Maximize2 from '@lucide/svelte/icons/maximize-2'
    import Pause from '@lucide/svelte/icons/pause'
    import Play from '@lucide/svelte/icons/play'
    import CameraView from '$lib/components/tracking/CameraView.svelte'
    import { m } from '$lib/paraglide/messages'
    import { settings } from '$lib/state/settings.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { Dialog, IconButton } from '$lib/ui'
    import AvatarView from './AvatarView.svelte'

    interface Props {
        /** The pane is dragged down to its heading. */
        collapsed: boolean
    }

    let { collapsed }: Props = $props()

    let paused = $state(false)
    let maximized = $state(false)

    // In the order the Tracking page has them
    const CAMERAS = [m.tracking_left_eye, m.tracking_right_eye, m.tracking_lower_face]

    let pane = $state<HTMLElement>()
    let dialog = $state<HTMLElement>()
    let view = $state<HTMLElement>()

    // There is one view, moved into the dialog and back: a second one would load the model again, and would not have the
    // picture a paused one holds or the angle it is seen from
    $effect(() => {
        const place = maximized && dialog ? dialog : pane

        if (view && place && view.parentElement !== place) place.append(view)
    })

    // The size setting is the one truth, so the chevron and the splitter handle can never disagree
    async function toggle() {
        const error = await settings.setPaneSize(PREVIEW_PANE_ID, collapsed ? PREVIEW_DEFAULT_PX : PREVIEW_HEADING_PX)

        if (error !== null) toasts.error(error)
    }
</script>

{#snippet pauseButton()}
    <IconButton
        size="sm"
        aria-label={paused ? m.calib_preview_resume() : m.calib_preview_pause()}
        variant={paused ? 'soft' : 'quiet'}
        onclick={() => (paused = !paused)}
    >
        {#if paused}
            <Play size="1em" aria-hidden="true" />
        {:else}
            <Pause size="1em" aria-hidden="true" />
        {/if}
    </IconButton>
{/snippet}

<section>
    <header style:height="{PREVIEW_HEADING_PX}px">
        <h2>{m.calib_preview_heading()}</h2>

        {@render pauseButton()}

        <IconButton size="sm" aria-label={m.calib_preview_larger()} onclick={() => (maximized = true)}>
            <Maximize2 size="1em" aria-hidden="true" />
        </IconButton>

        <IconButton
            size="sm"
            aria-label={collapsed ? m.calib_preview_expand() : m.calib_preview_collapse()}
            aria-expanded={!collapsed}
            onclick={toggle}
        >
            {#if collapsed}
                <ChevronUp size="1em" aria-hidden="true" />
            {:else}
                <ChevronDown size="1em" aria-hidden="true" />
            {/if}
        </IconButton>
    </header>

    <div class="body" bind:this={pane}>
        <div class="view" bind:this={view}>
            <!-- A collapsed pane draws nothing and holds no graphics context, unless the dialog shows its view -->
            {#if !collapsed || maximized}
                <AvatarView {paused} />
            {/if}
        </div>
    </div>
</section>

<Dialog bind:open={maximized} title={m.calib_preview_heading()} wide>
    <div class="large">
        <div class="stage" bind:this={dialog}></div>

        <!-- The cameras are only here: the pane is too small for them beside the avatar -->
        <div class="cameras">
            {#if maximized}
                {#each CAMERAS as title, stream (stream)}
                    <figure>
                        <CameraView {stream} label={title()} frozen={paused} />
                        <figcaption>{title()}</figcaption>
                    </figure>
                {/each}
            {/if}
        </div>
    </div>

    {#snippet actions()}
        {@render pauseButton()}
    {/snippet}
</Dialog>

<style>
    section {
        display: flex;
        flex-direction: column;
        height: 100%;
        padding: 0 var(--s-3);
    }

    header {
        display: flex;
        flex: none;
        align-items: center;
        gap: 2px;
    }

    /* Takes the room, which pushes the buttons to the right end */
    h2 {
        flex: 1;
        padding-left: var(--s-2);
        color: var(--ink-dim);
        font-family: var(--font-body);
        font-size: var(--fs-xs);
        font-weight: 500;
    }

    .body {
        flex: 1;
        min-height: 0;
        margin-bottom: var(--s-3);
        border-radius: var(--r-control);
        background: var(--void);
        overflow: hidden;
    }

    .view {
        height: 100%;
    }

    /* Three square pictures stacked are as high as the avatar beside them */
    .large {
        --height: min(70vh, 36rem);
        display: grid;
        grid-template-columns: minmax(0, 1fr) calc((var(--height) - 2 * var(--s-2)) / 3);
        gap: var(--s-3);
        height: var(--height);
    }

    .stage {
        min-height: 0;
        border-radius: var(--r-control);
        background: var(--void);
        overflow: hidden;
    }

    .cameras {
        display: grid;
        grid-template-rows: repeat(3, minmax(0, 1fr));
        gap: var(--s-2);
    }

    figure {
        position: relative;
        margin: 0;
    }

    figcaption {
        position: absolute;
        bottom: var(--s-2);
        left: var(--s-2);
        padding: 2px var(--s-3);
        border-radius: var(--r-pill);
        background: color-mix(in oklab, var(--void) 75%, transparent);
        color: var(--ink-dim);
        font-size: var(--fs-xs);
    }
</style>
