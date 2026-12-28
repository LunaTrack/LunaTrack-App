<script lang="ts">
    import type { Snippet } from 'svelte'
    import type { ConfigError } from '$lib/api/types'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import type { ConfigDraft, ConfigStore } from '$lib/state/config.svelte'
    import { Button } from '$lib/ui'

    interface Props {
        store: ConfigStore
        draft: ConfigDraft
        /** Ask before applying, with this question on the button after the first click. */
        applyConfirm?: string | null
        /** Replaces the plain draft Apply, for a form with something to add. */
        apply?: () => Promise<ConfigError | null>
        /** The Apply button's label, for a form whose Apply also saves. */
        applyLabel?: string
        /** Whether anything in the form waits for Apply at all. */
        showApply?: boolean
        /** Values in effect are not saved on the device yet, so an Apply that also saves has work without edits. */
        unsaved?: boolean
        disabled?: boolean
        /** The buttons share the width of their lines, for a narrow panel where they wrap. */
        fill?: boolean
        /** More buttons after Apply. */
        extra?: Snippet
    }

    let {
        store,
        draft,
        applyConfirm = null,
        apply = () => draft.apply(),
        applyLabel,
        showApply = true,
        unsaved = false,
        disabled = false,
        fill = false,
        extra
    }: Props = $props()

    /** How long the button waits for the second click before it relaxes. */
    const CONFIRM_MS = 3000

    let applying = $state(false)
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
        applying = true

        await apply()

        applying = false
    }
</script>

<div class="actions">
    <div class="buttons" class:fill>
        {#if showApply}
            <Button
                variant="primary"
                busy={applying}
                disabled={disabled || draft.pending || !(draft.dirty || unsaved)}
                onclick={clickApply}
            >
                {asking ? applyConfirm : (applyLabel ?? m.config_apply())}
            </Button>
        {/if}

        {@render extra?.()}
    </div>

    {#if unsaved && !draft.dirty && !applying && !disabled}
        <p class="unsaved" role="status" transition:reveal>{m.config_unsaved()}</p>
    {/if}

    <!-- A failure that names a field shows at that field -->
    {#if store.error !== null && store.errorKey === null}
        <p class="error" role="alert" transition:reveal>{store.error.text}</p>
    {/if}
</div>

<style>
    .actions {
        display: flex;
        flex-direction: column;
        gap: var(--s-2);
    }

    .buttons {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2);
    }

    /* An icon-only button keeps its square, so the ones with a label are the large ones */
    .fill > :global(button:not(.compact)) {
        flex: 1 1 auto;
    }

    .unsaved {
        color: var(--star-deep);
        font-size: var(--fs-sm);
        font-weight: 500;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
