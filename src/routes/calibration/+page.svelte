<script lang="ts">
    import { goto } from '$app/navigation'
    import { firstItemId } from '$lib/components/calibration/first-item'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'

    const first = $derived(firstItemId(calibration.layout))

    // The detail pane is never empty: the bare address opens the first item once the layout is there.
    // Without any item there is no target, so this cannot loop with the unknown-item redirect.
    $effect(() => {
        if (first) void goto(`/calibration/${first}`, { replaceState: true })
    })
</script>

{#if !first}
    <p class="quiet">{m.calib_no_items()}</p>
{/if}

<style>
    .quiet {
        padding: var(--s-6);
        color: var(--ink-dim);
    }
</style>
