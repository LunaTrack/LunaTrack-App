<script lang="ts">
    import type { Snippet } from 'svelte'

    let { children }: { children: Snippet } = $props()
</script>

<!-- The bottom padding keeps the last content clear of the floating dock -->
<div class="page">
    {@render children()}
</div>

<style>
    .page {
        display: grid;
        align-content: start;
        gap: var(--s-5);
        padding: var(--page-top) var(--gutter) var(--dock-clearance);
    }
</style>
