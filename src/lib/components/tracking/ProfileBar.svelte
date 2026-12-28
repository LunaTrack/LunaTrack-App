<script lang="ts">
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { profile } from '$lib/state/profile.svelte'
    import { Button } from '$lib/ui'

    // The settings live on this PC; the device keeps a copy only when asked, since that writes its flash. The panel's
    // footer has the button for it, and Settings > General can turn on saving by itself.
    const view = $derived(profile.value)
    const sync = $derived(view?.sync ?? 'idle')

    const status = $derived.by(() => {
        if (sync === 'syncing') return m.profile_syncing()
        if (sync === 'failed') return m.profile_failed({ error: view?.error ?? '' })

        switch (view?.deviceCopy) {
            case 'same':
                return m.profile_same()
            case 'older':
                return m.profile_older()
            default:
                return m.profile_unknown()
        }
    })
</script>

<div class="bar">
    <p class="status" class:warn={sync === 'failed'} role="status">{status}</p>

    {#if sync === 'failed'}
        <div transition:reveal><Button size="sm" onclick={() => profile.retry()}>{m.profile_retry()}</Button></div>
    {/if}

    {#if profile.error !== null || (view?.error && sync !== 'failed')}
        <p class="error" role="alert" transition:reveal>{profile.error ?? view?.error}</p>
    {/if}
</div>

<style>
    .bar {
        display: flex;
        flex-direction: column;
        gap: var(--s-2);
    }

    /* Nothing is lost while the device's copy differs, so the state stays in the background; only a failure stands out */
    .status {
        color: var(--ink-dim);
        font-size: var(--fs-xs);

        &.warn {
            color: var(--star-deep);
            font-size: var(--fs-sm);
        }
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
