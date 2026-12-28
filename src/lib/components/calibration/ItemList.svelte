<script lang="ts">
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { itemProvided } from '$lib/state/tracking'
    import { tracking } from '$lib/state/tracking.svelte'
    import { Collapsible, SplitPane } from '$lib/ui'
    import { glide } from '$lib/ui/glide'
    import ItemRow from './ItemRow.svelte'
    import PreviewPane, { PREVIEW_DEFAULT_PX, PREVIEW_HEADING_PX, PREVIEW_PANE_ID } from './PreviewPane.svelte'

    // Simulated input feeds every axis, so nothing is marked then
    const simulated = $derived(calibration.live?.inputSource === 'simulated')
</script>

<!-- The list column: groups and items on top, the preview under them. The list scrolls by itself. -->
<div class="column">
    <SplitPane
        id={PREVIEW_PANE_ID}
        orientation="horizontal"
        side="end"
        defaultSize={PREVIEW_DEFAULT_PX}
        min={120}
        max={420}
        collapseAt={90}
        collapsedSize={PREVIEW_HEADING_PX}
        label={m.calib_preview_resize()}
    >
        {#snippet pane({ collapsed })}
            <PreviewPane {collapsed} />
        {/snippet}

        <nav aria-label={m.calib_list_label()}>
            {#each calibration.layout?.groups ?? [] as group (group.id)}
                <Collapsible
                    bind:open={
                        () => !settings.isGroupCollapsed(group.id), open => void settings.setGroupCollapsed(group.id, !open)
                    }
                >
                    {#snippet title()}<span class="group">{layoutLabel(group.label)}</span>{/snippet}

                    <div class="items" {@attach glide("[aria-current='page']")}>
                        {#each group.items as item (item.id)}
                            <ItemRow
                                {item}
                                calib={calibration.itemCalib(item.id)}
                                notProvided={!simulated && !itemProvided(tracking.state, item.id)}
                            />
                        {/each}
                    </div>
                </Collapsible>
            {/each}
        </nav>
    </SplitPane>
</div>

<style>
    .column {
        height: 100%;
        background: var(--dusk);
    }

    nav {
        display: flex;
        flex-direction: column;
        gap: var(--s-1);
        height: 100%;
        padding: var(--s-3);
        overflow-y: auto;
    }

    /* Small and quiet: the group names only tell where a run of items starts */
    .group {
        font-size: var(--fs-xs);
        font-weight: 500;
    }

    .items {
        display: flex;
        flex-direction: column;
        gap: 4px;
    }
</style>
