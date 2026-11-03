<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        title: string
        children: Snippet
    }

    let { title, children }: Props = $props()
</script>

<section>
    <h2>{title}</h2>

    {@render children()}
</section>

<style>
    section {
        display: grid;
        gap: var(--s-4);

        &:not(:first-child) {
            padding-top: var(--s-6);
            border-top: 1px solid var(--twilight);
        }
    }

    h2 {
        font-size: var(--fs-xl);
    }
</style>
