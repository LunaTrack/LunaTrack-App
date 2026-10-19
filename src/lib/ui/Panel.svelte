<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        heading?: Snippet
        children?: Snippet
    }

    let { heading, children }: Props = $props()
</script>

<section class="panel">
    {#if heading}
        <h2>{@render heading()}</h2>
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

    h2 {
        font-size: var(--fs-xl);
    }
</style>
