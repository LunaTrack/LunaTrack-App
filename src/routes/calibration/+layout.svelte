<script lang="ts">
    import { onMount, type Snippet } from 'svelte'
    import Page from '$lib/components/shell/Page.svelte'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Badge, Button, Panel } from '$lib/ui'

    let { children }: { children: Snippet } = $props()

    let retrying = $state(false)

    onMount(() => {
        void calibration.load()
    })

    async function retry() {
        retrying = true
        await calibration.load()
        retrying = false
    }
</script>

<Page>
    <div class="layout">
        <aside>
            <Panel>
                {#snippet heading()}{m.calib_preview_heading()}{/snippet}

                <p class="quiet">{m.calib_preview_later()}</p>
            </Panel>
        </aside>

        <div class="content">
            <header>
                <Badge tone="info">{m.calib_badge_simulated()}</Badge>
            </header>

            {#if calibration.warning}
                <p class="warning">{m.calib_using_builtin({ warning: calibration.warning })}</p>
            {/if}

            {#if calibration.loaded}
                {@render children()}
            {:else if calibration.error}
                <div class="failed" role="alert">
                    <p>{m.calib_load_failed()}</p>
                    <p class="quiet">{calibration.error}</p>

                    <Button busy={retrying} onclick={retry}>{m.calib_retry()}</Button>
                </div>
            {:else}
                <p class="quiet">{m.calib_loading()}</p>
            {/if}
        </div>
    </div>
</Page>

<style>
    /* Fills what is left under the header and above the dock; only the content column scrolls */
    .layout {
        display: grid;
        grid-template-columns: minmax(14rem, 18rem) minmax(0, 1fr);
        gap: var(--s-6);
        height: calc(100vh - var(--header-h) - var(--dock-clearance));
    }

    aside {
        min-height: 0;
    }

    .content {
        display: flex;
        flex-direction: column;
        gap: var(--s-4);
        min-height: 0;
        overflow-y: auto;
        padding-right: var(--s-2);
    }

    header {
        display: flex;
        justify-content: flex-end;
    }

    .warning {
        color: var(--warn);
        font-size: var(--fs-sm);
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
