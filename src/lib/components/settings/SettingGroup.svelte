<script lang="ts">
    import type { Snippet } from 'svelte'
    import { Panel } from '$lib/ui'

    interface Props {
        title: string
        children: Snippet
    }

    let { title, children }: Props = $props()
</script>

<!-- One surface per group; the panel draws the line under the heading -->
<Panel>
    {#snippet heading()}{title}{/snippet}

    <div class="body">
        {@render children()}
    </div>
</Panel>

<style>
    .body {
        display: grid;
        gap: var(--s-4);
    }

    /* A line between rows; the row's own padding mirrors the grid gap above it, so the line sits halfway */
    .body > :global(* + .setting) {
        padding-top: var(--s-4);
        border-top: 1px solid var(--twilight-hi);
    }
</style>
