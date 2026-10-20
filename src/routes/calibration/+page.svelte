<script lang="ts">
    import ItemTile from '$lib/components/calibration/ItemTile.svelte'
    import { layoutLabel } from '$lib/calibration/labels'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { Badge } from '$lib/ui'
</script>

{#each calibration.layout?.groups ?? [] as group, index (group.id)}
    <section>
        <div class="heading">
            <h2>{layoutLabel(group.label)}</h2>

            <!-- The page has no title row of its own, so the badge sits at the end of the first heading -->
            {#if index === 0}
                <Badge tone="info">{m.calib_badge_simulated()}</Badge>
            {/if}
        </div>

        <div class="tiles">
            {#each group.items as item (item.id)}
                <ItemTile {item} calib={calibration.itemCalib(item.id)} />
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

    .heading {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
    }

    h2 {
        font-size: var(--fs-xl);
    }

    .tiles {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(16rem, 1fr));
        gap: var(--s-3);
    }
</style>
