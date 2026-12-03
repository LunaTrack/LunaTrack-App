<script lang="ts">
    import { onMount } from 'svelte'
    import { m } from '$lib/paraglide/messages'
    import { tracking } from '$lib/state/tracking.svelte'
    import TrackingOutputGroup from './TrackingOutputGroup.svelte'
    import TrackingSlotGroup from './TrackingSlotGroup.svelte'

    // The state and the timing figures are read while this page is open, and stop when it closes
    onMount(() => tracking.watch())
</script>

{#if tracking.state && !tracking.state.usable}
    <p class="note">{m.track_unavailable()}</p>
{/if}

{#if tracking.state?.paused}
    <p class="note" role="status">{m.track_paused()}</p>
{/if}

<TrackingSlotGroup slot="eye" />
<TrackingSlotGroup slot="face" />
<TrackingOutputGroup />

<!-- A failed read that no slot owns, such as the state not coming back -->
{#if tracking.error && tracking.errorSlot === null}
    <p class="error" role="alert">{tracking.error}</p>
{/if}

<style>
    .note {
        color: var(--ink-dim);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
