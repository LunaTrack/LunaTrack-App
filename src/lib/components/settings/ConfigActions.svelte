<script lang="ts">
    import { Portal } from 'bits-ui'
    import type { ConfigError, ConfigKey } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import type { ConfigDraft, ConfigStore } from '$lib/state/config.svelte'
    import { Button } from '$lib/ui'

    interface Props {
        store: ConfigStore
        draft: ConfigDraft
        /** What Save persists; empty for the whole domain. */
        saveKeys: ConfigKey[]
        /** Says exactly what becomes the boot default. */
        saveHint: string
        /** Ask before applying, with this question on the button after the first click. */
        applyConfirm?: string | null
        /** Replaces the plain draft Apply, for a form with something to add. */
        apply?: () => Promise<ConfigError | null>
        /** Whether anything in the form waits for Apply at all. */
        showApply?: boolean
        /** An island fixed to the window's bottom right corner, whatever the page's scroll. */
        floating?: boolean
        disabled?: boolean
    }

    let {
        store,
        draft,
        saveKeys,
        saveHint,
        applyConfirm = null,
        apply = () => draft.apply(),
        showApply = true,
        floating = false,
        disabled = false
    }: Props = $props()

    /** How long the button waits for the second click before it relaxes. */
    const CONFIRM_MS = 3000

    let saving = $state(false)
    let saved = $state(false)
    let armed = $state(false)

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
    <div class="buttons">
        {#if showApply}
            <Button variant="primary" disabled={disabled || !draft.dirty || draft.pending} onclick={clickApply}>
                {asking ? applyConfirm : m.config_apply()}
            </Button>
        {/if}

        <!-- Save persists what is in effect, so unapplied edits would silently stay out of it -->
        <Button variant="secondary" disabled={disabled || draft.dirty || saving} onclick={save}>{m.config_save()}</Button>

        {#if saved}
            <span class="saved">{m.config_saved()}</span>
        {/if}
    </div>

    <p class="hint">{draft.dirty ? m.config_apply_before_save() : saveHint}</p>

    <!-- A failure that names a field shows at that field -->
    {#if store.error !== null && store.errorKey === null}
        <p class="error" role="alert">{store.error.text}</p>
    {/if}
{/snippet}

{#if floating}
    <!-- In the body: the page's scroll region must not become what the island is fixed to -->
    <Portal>
        <div class="actions island">{@render actions()}</div>
    </Portal>

    <!-- The end of the page can scroll out from under the island -->
    <div class="reserve"></div>
{:else}
    <div class="actions">{@render actions()}</div>
{/if}

<style>
    .actions {
        display: grid;
        gap: var(--s-2);

        /* Under the dialogs, over the dock */
        &.island {
            position: fixed;
            right: var(--s-6);
            bottom: var(--s-6);
            z-index: 20;
            width: min(24rem, calc(100vw - 2 * var(--s-6)));
            padding: var(--s-4);
            border-radius: var(--r-panel);
            background: var(--twilight);
            box-shadow: var(--lift);
        }
    }

    .reserve {
        height: 9rem;
    }

    .buttons {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2);
    }

    .saved {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
