<script lang="ts">
    import { onMount, type Snippet } from 'svelte'
    import ItemList from '$lib/components/calibration/ItemList.svelte'
    import { m } from '$lib/paraglide/messages'
    import { simpleEdits } from '$lib/state/calibration'
    import { calibration } from '$lib/state/calibration.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { tracking } from '$lib/state/tracking.svelte'
    import { Button, SplitPane } from '$lib/ui'

    let { children }: { children: Snippet } = $props()

    let retrying = $state(false)

    // Simple mode holds nothing it does not show, so an item that holds more (a file from before the switch existed)
    // counts as Advanced. A failed save only means this is worked out again next time.
    async function load() {
        await calibration.load()

        const held = (calibration.layout?.groups ?? [])
            .flatMap(group => group.items)
            .filter(item => item.advanced && !settings.isAdvanced(item.id))
            .filter(item => simpleEdits(item, calibration.itemCalib(item.id)).length > 0)
            .map(item => item.id)

        if (held.length > 0) void settings.update({ advancedItems: [...settings.value.advancedItems, ...held] })
    }

    onMount(() => {
        void load()
    })

    // The no-data notes and the item marks need the tracking state while a calibration page is open
    onMount(() => tracking.watch())

    async function retry() {
        retrying = true
        await load()
        retrying = false
    }
</script>

<!-- Neither the list nor the detail can show before the layout is there, so the whole workbench waits for it -->
{#if calibration.loaded}
    <SplitPane id="calibration.list" defaultSize={232} min={180} max={380} label={m.calib_list_resize()}>
        {#snippet pane()}
            <ItemList />
        {/snippet}

        <div class="detail">
            {#if calibration.warning}
                <p class="warning">{m.calib_using_builtin({ warning: calibration.warning })}</p>
            {/if}

            <div class="body">
                {@render children()}
            </div>
        </div>
    </SplitPane>
{:else}
    <div class="state">
        {#if calibration.error}
            <div class="failed" role="alert">
                <p>{m.calib_load_failed()}</p>
                <p class="quiet">{calibration.error}</p>

                <Button busy={retrying} onclick={retry}>{m.calib_retry()}</Button>
            </div>
        {:else}
            <p class="quiet">{m.calib_loading()}</p>
        {/if}
    </div>
{/if}

<style>
    /* The page below scrolls by itself; this column only stacks the warning above it */
    .detail {
        display: flex;
        flex-direction: column;
        height: 100%;
    }

    .body {
        flex: 1;
        min-height: 0;
    }

    .warning {
        flex: none;
        padding: var(--s-3) var(--s-6) 0;
        color: var(--warn);
        font-size: var(--fs-sm);
    }

    .state {
        height: 100%;
        padding: var(--s-6);
        overflow-y: auto;
    }

    .quiet {
        color: var(--ink-dim);
    }

    .failed {
        display: grid;
        justify-items: start;
        gap: var(--s-2);
    }
</style>
