<script lang="ts">
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { SplitPane } from '$lib/ui'
    import ItemRow from './ItemRow.svelte'
    import PreviewPane, { PREVIEW_DEFAULT_PX, PREVIEW_HEADING_PX, PREVIEW_PANE_ID } from './PreviewPane.svelte'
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
            {#each calibration.layout?.groups ?? [] as group, index (group.id)}
                <h2 class:first={index === 0}>{layoutLabel(group.label)}</h2>

                {#each group.items as item (item.id)}
                    <ItemRow {item} calib={calibration.itemCalib(item.id)} />
                {/each}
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
        gap: 4px;
        height: 100%;
        padding: var(--s-3);
        overflow-y: auto;
    }

    /* Small and quiet: the group names only tell where a run of items starts */
    h2 {
        margin: var(--s-3) var(--s-3) var(--s-1);
        color: var(--ink-dim);
        font-family: var(--font-body);
        font-size: var(--fs-xs);
        font-weight: 500;

        &.first {
            margin-top: var(--s-1);
        }
    }
</style>
