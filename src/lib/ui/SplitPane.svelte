<script lang="ts">
    import type { Snippet } from 'svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { resizeTo } from './splitter'
    import Splitter from './Splitter.svelte'

    interface Props {
        /** Names the pane in the settings file, which remembers its size. */
        id: string
        /** `vertical` puts the panes side by side, `horizontal` stacks them. */
        orientation?: 'vertical' | 'horizontal'
        /** Where the sized pane sits: before or after the flexible remainder. */
        side?: 'start' | 'end'
        /** Size in px when none is remembered. */
        defaultSize: number
        min: number
        max: number
        /** Dragging below this size collapses the pane. */
        collapseAt?: number
        /** Size of the collapsed pane; 0 by default. */
        collapsedSize?: number
        /** Accessible name of the splitter. */
        label: string
        /** The sized pane. */
        pane: Snippet<[{ size: number; collapsed: boolean }]>
        /** The flexible remainder. */
        children: Snippet
    }

    let {
        id,
        orientation = 'vertical',
        side = 'start',
        defaultSize,
        min,
        max,
        collapseAt,
        collapsedSize = 0,
        label,
        pane,
        children
    }: Props = $props()

    // While dragging the draft wins, so the settings file is written once, on release
    let draft = $state<number | null>(null)
    let dragging = $state(false)

    // A remembered size may be older than today's limits
    const size = $derived(draft ?? resizeTo(settings.paneSize(id, defaultSize), { min, max, collapseAt, collapsedSize }))

    // Read from the setting, so a pane collapsed from outside (a button elsewhere) follows
    const collapsed = $derived(collapseAt !== undefined && size === collapsedSize)

    const tracks = $derived(side === 'start' ? `${size}px 7px minmax(0, 1fr)` : `minmax(0, 1fr) 7px ${size}px`)

    async function commit(next: number) {
        const error = await settings.setPaneSize(id, next)

        if (error !== null) toasts.error(error)

        // A newer drag may already be running; only drop the draft this commit belongs to
        if (draft === next) draft = null
    }

    function reset() {
        draft = defaultSize
        void commit(defaultSize)
    }
</script>

<div
    class="split"
    class:gliding={!dragging}
    style:grid-template-columns={orientation === 'vertical' ? tracks : undefined}
    style:grid-template-rows={orientation === 'horizontal' ? tracks : undefined}
>
    {#if side === 'start'}
        <div class="region">{@render pane({ size, collapsed })}</div>
    {:else}
        <div class="region">{@render children()}</div>
    {/if}

    <Splitter
        {orientation}
        {size}
        {min}
        {max}
        {collapseAt}
        {collapsedSize}
        invert={side === 'end'}
        aria-label={label}
        onResize={next => (draft = next)}
        onCommit={commit}
        onReset={reset}
        bind:dragging
    />

    {#if side === 'start'}
        <div class="region">{@render children()}</div>
    {:else}
        <div class="region">{@render pane({ size, collapsed })}</div>
    {/if}
</div>

<style>
    .split {
        display: grid;
        width: 100%;
        height: 100%;
        min-width: 0;
        min-height: 0;
    }

    /* A size that is set, as by a button or a double click, is glided to; a drag is followed at once */
    .gliding {
        transition:
            grid-template-columns var(--t-mid) var(--ease),
            grid-template-rows var(--t-mid) var(--ease);
    }

    /* The content decides its own scrolling */
    .region {
        min-width: 0;
        min-height: 0;
        overflow: hidden;
    }
</style>
