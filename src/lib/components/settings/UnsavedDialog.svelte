<script lang="ts">
    import { beforeNavigate, goto } from '$app/navigation'
    import type { ConfigError, ConfigKey } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import type { ConfigDraft, ConfigStore } from '$lib/state/config.svelte'
    import { Button, Dialog } from '$lib/ui'

    interface Props {
        store: ConfigStore
        draft: ConfigDraft
        /** What saving persists; empty for the whole domain. */
        saveKeys: ConfigKey[]
        /** Replaces the plain draft Apply, for a form with something to add. */
        apply?: () => Promise<ConfigError | null>
        /** What applying these edits would cause, shown before the choice. */
        warning?: string | null
        /** Whether saving right after applying can work; a dropped connection cannot save. */
        canSave?: boolean
    }

    let { store, draft, saveKeys, apply = () => draft.apply(), warning = null, canSave = true }: Props = $props()

    // What the user tried to do, which goes ahead once the edits are dealt with. Null keeps the dialog closed.
    let next = $state<(() => void) | null>(null)
    let busy = $state(false)

    /**
     * Do something that takes the form out of view, asking first if it holds edits.
     *
     * @param go What the user tried to do.
     */
    export function leave(go: () => void): void {
        if (draft.dirty) next = go
        else go()
    }

    // Leaving the page ends the form and its edits. Closing the window cannot wait for an answer.
    beforeNavigate(navigation => {
        if (navigation.type === 'leave' || !navigation.to || !draft.dirty) return

        const url = navigation.to.url

        navigation.cancel()
        next = () => void goto(url)
    })

    function proceed() {
        const go = next

        next = null
        go?.()
    }

    function discard() {
        draft.discard()
        proceed()
    }

    /** Apply and maybe save. A failure names its field on the form, so the user stays there to see it. */
    async function resolve(save: boolean) {
        busy = true

        const failure = (await apply()) ?? (save ? await store.save(saveKeys) : null)

        busy = false

        if (failure === null) proceed()
        else next = null
    }
</script>

<!-- Escape or a click outside goes back to the form with its edits -->
<Dialog
    bind:open={
        () => next !== null,
        open => {
            if (!open && !busy) next = null
        }
    }
    title={m.unsaved_title()}
>
    <p>{m.unsaved_body()}</p>

    {#if warning}
        <p class="warning">{warning}</p>
    {/if}

    {#snippet actions()}
        <Button variant="secondary" disabled={busy} onclick={discard}>{m.unsaved_discard()}</Button>
        <Button variant="secondary" disabled={busy} onclick={() => resolve(false)}>{m.config_apply()}</Button>

        {#if canSave}
            <Button variant="primary" disabled={busy} onclick={() => resolve(true)}>{m.unsaved_apply_save()}</Button>
        {/if}
    {/snippet}
</Dialog>

<style>
    .warning {
        margin-top: var(--s-2);
        color: var(--warn);
    }
</style>
