<script lang="ts">
    import type { Snippet } from 'svelte'
    import type { ConfigError, ConfigKey } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import type { ConfigDraft, ConfigStore } from '$lib/state/config.svelte'
    import { Button } from '$lib/ui'

    interface Props {
        store: ConfigStore
        draft: ConfigDraft
        /** What Save persists; empty for the whole domain. */
        saveKeys?: ConfigKey[]
        /** Ask before applying, with this question on the button after the first click. */
        applyConfirm?: string | null
        /** Replaces the plain draft Apply, for a form with something to add. */
        apply?: () => Promise<ConfigError | null>
        /** Whether anything in the form waits for Apply at all. */
        showApply?: boolean
        disabled?: boolean
        /** The buttons share the width of their lines, for a narrow panel where they wrap. */
        fill?: boolean
        /** More buttons after Save. */
        extra?: Snippet
        /** Whether the form saves on the device apart from Apply; without it the notes about saving go too. */
        showSave?: boolean
        /** The Apply button's label, for a form whose Apply also saves. */
        applyLabel?: string
    }

    let {
        store,
        draft,
        saveKeys = [],
        applyConfirm = null,
        apply = () => draft.apply(),
        showApply = true,
        disabled = false,
        fill = false,
        extra,
        showSave = true,
        applyLabel
    }: Props = $props()

    /** How long the button waits for the second click before it relaxes. */
    const CONFIRM_MS = 3000

    let saving = $state(false)
    let saved = $state(false)
    let armed = $state(false)

    // Only what this Save would keep. Elsewhere is worth a word too: Tracking saves one target at a time.
    const unsavedHere = $derived(store.hasUnsaved(saveKeys))
    const unsavedElsewhere = $derived(!unsavedHere && store.hasUnsaved())

    // The question only stands while what it asks about does.
    const asking = $derived(armed && applyConfirm !== null)

    $effect(() => {
        if (!armed) return

        const timer = setTimeout(() => (armed = false), CONFIRM_MS)

        return () => clearTimeout(timer)
    })

    async function clickApply() {
        if (applyConfirm !== null && !armed) {
            armed = true

            return
        }

        armed = false
        saved = false

        await apply()
    }

    async function save() {
        saving = true
        saved = false

        saved = (await store.save(saveKeys)) === null
        saving = false
    }
</script>

{#snippet actions()}
    <div class="buttons" class:fill>
        {#if showApply}
            <Button variant="primary" disabled={disabled || !draft.dirty || draft.pending} onclick={clickApply}>
                {asking ? applyConfirm : (applyLabel ?? m.config_apply())}
            </Button>
        {/if}

        {#if showSave}
            <!-- Save persists what is in effect, so unapplied edits would silently stay out of it -->
            <Button variant="secondary" disabled={disabled || draft.dirty || saving} onclick={save}>{m.config_save()}</Button>
        {/if}

        {@render extra?.()}

        {#if showSave && saved && !unsavedHere}
            <span class="saved">{m.config_saved()}</span>
        {/if}
    </div>

    {#if showSave && draft.dirty}
        <p class="hint">{m.config_apply_before_save()}</p>
    {/if}

    {#if showSave && !disabled && (unsavedHere || unsavedElsewhere)}
        <p class="unsaved" role="status">{unsavedHere ? m.config_unsaved() : m.config_unsaved_elsewhere()}</p>
    {/if}

    <!-- A failure that names a field shows at that field -->
    {#if store.error !== null && store.errorKey === null}
        <p class="error" role="alert">{store.error.text}</p>
    {/if}
{/snippet}

<div class="actions">{@render actions()}</div>

<style>
    .actions {
        display: grid;
        gap: var(--s-2);
    }

    .buttons {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2);
    }

    .fill > :global(button) {
        flex: 1 1 auto;
    }

    .saved {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .hint {
        color: var(--star);
        font-size: var(--fs-sm);
    }

    .unsaved {
        color: var(--star);
        font-size: var(--fs-sm);
        font-weight: 500;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
