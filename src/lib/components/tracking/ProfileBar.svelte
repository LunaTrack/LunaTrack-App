<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { profile } from '$lib/state/profile.svelte'
    import { Button, Switch } from '$lib/ui'

    // The settings live on this PC; the device keeps a copy only when asked, since that writes its flash.
    const view = $derived(profile.value)
    const sync = $derived(view?.sync ?? 'idle')
    const saving = $derived(view?.saving === true)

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

    const autoId = 'profile-auto-save'
</script>

<div class="bar">
    <p class="status" class:warn={sync === 'failed' || view?.deviceCopy === 'older'} role="status">{status}</p>

    <div class="buttons">
        {#if sync === 'failed'}
            <Button onclick={() => profile.retry()}>{m.profile_retry()}</Button>
        {/if}

        <Button
            variant="secondary"
            busy={saving}
            disabled={sync !== 'synced' || saving || view?.deviceCopy === 'same'}
            onclick={() => profile.save()}
        >
            {saving ? m.profile_saving() : m.profile_save()}
        </Button>
    </div>

    <div class="auto">
        <Switch
            id={autoId}
            checked={view?.autoSave === true}
            disabled={view === null}
            onCheckedChange={checked => profile.setAutoSave(checked)}
        />
        <label for={autoId}>{m.profile_auto()}</label>
    </div>

    <p class="note">{m.profile_note()}</p>

    {#if profile.error !== null || (view?.error && sync !== 'failed')}
        <p class="error" role="alert">{profile.error ?? view?.error}</p>
    {/if}
</div>

<style>
    .bar {
        display: grid;
        gap: var(--s-2);
    }

    .status {
        font-size: var(--fs-sm);

        &.warn {
            color: var(--star);
        }
    }

    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);
    }

    .auto {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        font-size: var(--fs-sm);
    }

    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
