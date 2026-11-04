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
    import { m } from '$lib/paraglide/messages'
    import { settings } from '$lib/state/settings.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { IconButton } from '$lib/ui'

    interface Props {
        /** The pane is dragged down to its heading. */
        collapsed: boolean
    }

    let { collapsed }: Props = $props()

    // The size setting is the one truth, so the chevron and the splitter handle can never disagree
    async function toggle() {
        const error = await settings.setPaneSize(PREVIEW_PANE_ID, collapsed ? PREVIEW_DEFAULT_PX : PREVIEW_HEADING_PX)

        if (error !== null) toasts.error(error)
    }
</script>

<section>
    <header style:height="{PREVIEW_HEADING_PX}px">
        <h2>{m.calib_preview_heading()}</h2>

        <!-- Both wait for the 3D view, which comes later -->
        <IconButton size="sm" aria-label={m.calib_preview_pause()} disabled>
            <Pause size="1em" aria-hidden="true" />
        </IconButton>

        <IconButton size="sm" aria-label={m.calib_preview_larger()} disabled>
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

    <div class="body">
        <p>{m.calib_preview_later()}</p>
    </div>
</section>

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
        display: grid;
        flex: 1;
        place-items: center;
        min-height: 0;
        margin-bottom: var(--s-3);
        padding: var(--s-3);
        border-radius: var(--r-control);
        background: var(--void);
        overflow: hidden;
    }

    p {
        color: var(--ink-dim);
        font-size: var(--fs-xs);
        text-align: center;
    }
</style>
