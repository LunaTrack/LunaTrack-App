<script lang="ts">
    import CircleCheck from '@lucide/svelte/icons/circle-check'
    import CircleX from '@lucide/svelte/icons/circle-x'
    import TriangleAlert from '@lucide/svelte/icons/triangle-alert'
    import { updatePhaseText } from '$lib/components/settings/updateText'
    import { m } from '$lib/paraglide/messages'
    import { updateOutcome } from '$lib/state/update'
    import { update } from '$lib/state/update.svelte'
    import { Button, Dialog } from '$lib/ui'

    const outcome = $derived(updateOutcome(update.phase))

    const titles = {
        success: () => m.update_result_success(),
        failure: () => m.update_result_failure(),
        unfinished: () => m.update_result_unfinished()
    }
</script>

<!-- Here and not on the Firmware tab: an update goes on when the page changes, and its result must still be seen -->
{#if outcome !== null && update.phase !== null}
    <Dialog bind:open={() => true, open => !open && update.dismiss()} title={titles[outcome]()}>
        <div class="result {outcome}">
            <span class="icon">
                {#if outcome === 'success'}
                    <CircleCheck size="1.5rem" aria-hidden="true" />
                {:else if outcome === 'failure'}
                    <CircleX size="1.5rem" aria-hidden="true" />
                {:else}
                    <TriangleAlert size="1.5rem" aria-hidden="true" />
                {/if}
            </span>

            <p>{updatePhaseText(update.phase)}</p>
        </div>

        {#snippet actions()}
            <Button variant="primary" onclick={() => update.dismiss()}>{m.common_ok()}</Button>
        {/snippet}
    </Dialog>
{/if}

<style>
    .result {
        display: flex;
        align-items: flex-start;
        gap: var(--s-3);
        overflow-wrap: anywhere;
    }

    .icon {
        flex: none;
        display: grid;
    }

    p {
        min-width: 0;
    }

    .success .icon {
        color: var(--ok);
    }

    .failure .icon {
        color: var(--bad);
    }

    .unfinished .icon {
        color: var(--warn);
    }
</style>
