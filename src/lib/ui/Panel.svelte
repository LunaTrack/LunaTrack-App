<script lang="ts">
    import type { Snippet } from 'svelte'
    import Separator from './Separator.svelte'

    interface Props {
        heading?: Snippet
        /** Shown at the right end of the heading row, such as a status badge. */
        aside?: Snippet
        children?: Snippet
    }

    let { heading, aside, children }: Props = $props()
</script>

<section class="panel">
    {#if heading}
        <header>
            <h2>{@render heading()}</h2>
            {@render aside?.()}
        </header>

        <Separator />
    {/if}

    {@render children?.()}
</section>

<style>
    /* A column of flex, not a grid, so the gap of a row that opens or closes goes with it (`reveal`) */
    .panel {
        display: flex;
        flex-direction: column;
        gap: var(--s-4);
        padding: var(--s-5);
        border-radius: var(--r-panel);
        background: var(--dusk);
    }

    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: var(--s-2) var(--s-3);
    }

    /* The board's panel heading is body-sized; the line under it does the separating */
    h2 {
        font-size: var(--fs-md);
    }
</style>
