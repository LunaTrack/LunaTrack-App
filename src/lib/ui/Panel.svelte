<script lang="ts">
    import type { Snippet } from 'svelte'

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
    {/if}

    {@render children?.()}
</section>

<style>
    .panel {
        display: grid;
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

    h2 {
        font-size: var(--fs-xl);
    }
</style>
