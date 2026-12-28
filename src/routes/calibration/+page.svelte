<script lang="ts">
    import { goto } from '$app/navigation'
    import { openingItemId } from '$lib/components/calibration/first-item'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { place } from '$lib/state/place.svelte'

    const opening = $derived(openingItemId(calibration.layout, place.item))

    // The detail pane is never empty: the bare address opens an item once the layout is there.
    // Without any item there is no target, so this cannot loop with the unknown-item redirect.
    $effect(() => {
        if (opening) void goto(`/calibration/${opening}`, { replaceState: true })
    })
</script>

{#if !opening}
    <p class="quiet">{m.calib_no_items()}</p>
{/if}

<style>
    .quiet {
        padding: var(--s-6);
        color: var(--ink-dim);
    }
</style>
