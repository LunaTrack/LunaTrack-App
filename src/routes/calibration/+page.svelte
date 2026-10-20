<script lang="ts">
    import ItemTile from '$lib/components/calibration/ItemTile.svelte'
    import { layoutLabel } from '$lib/calibration/labels'
    import { calibration } from '$lib/state/calibration.svelte'

    /** Whether any side of an item maps with a graph. */
    function usesGraph(id: string): boolean {
        return Object.values(calibration.itemCalib(id)?.sides ?? {}).some(side => side.mode === 'graph')
    }
</script>

{#each calibration.layout?.groups ?? [] as group (group.id)}
    <section>
        <h2>{layoutLabel(group.label)}</h2>

        <div class="tiles">
            {#each group.items as item (item.id)}
                <ItemTile {item} graph={usesGraph(item.id)} />
            {/each}
        </div>
    </section>
{/each}

<style>
    section {
        display: grid;
        gap: var(--s-3);
    }

    /* A rule between groups carries meaning here: it is where one group ends */
    section + section {
        padding-top: var(--s-4);
        border-top: 1px solid var(--twilight);
    }

    h2 {
        font-size: var(--fs-xl);
    }

    .tiles {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(12rem, 1fr));
        gap: var(--s-3);
    }
</style>
