<script lang="ts">
    import { openLink } from '$lib/links'
    import { m } from '$lib/paraglide/messages'
    import { calibration } from '$lib/state/calibration.svelte'
    import { firstRun } from '$lib/state/firstRun.svelte'
    import { releasePage, type Product } from '$lib/state/releases'
    import { releases } from '$lib/state/releases.svelte'
    import { tracking } from '$lib/state/tracking.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { update } from '$lib/state/update.svelte'
    import { Button, Dialog } from '$lib/ui'
    import { RELEASE_TEXTS } from './releaseText'

    // It waits for whatever leads the user through something, which a dialog would interrupt, and for a firmware update,
    // whose result has a dialog of its own
    const occupied = $derived(
        firstRun.open || tutorial.running || tutorial.settingUp || calibration.job !== null || update.phase !== null
    )

    // One at a time; closing it brings the next
    const product = $derived(occupied ? null : releases.popup)

    function openPage(of: Product) {
        releases.dismiss()
        void openLink(releasePage(of))
    }

    // The dialog stays until the model is there, and shows with the button that it is coming
    async function downloadLeap() {
        await tracking.downloadLeap()

        // A new model closes it by itself, and another product's may have come up
        if (releases.popup === 'leap') releases.dismiss()
    }
</script>

{#if product !== null}
    {@const versions = { current: releases.running[product] ?? '-', latest: releases.newer[product] ?? '-' }}

    <Dialog bind:open={() => true, open => !open && releases.dismiss()} title={RELEASE_TEXTS[product].title()}>
        <p>{RELEASE_TEXTS[product].text(versions)}</p>
        <p class="note">{m.app_update_note()}</p>

        {#snippet actions()}
            <Button onclick={() => releases.dismiss()}>{m.app_update_later()}</Button>

            {#if product === 'leap'}
                <Button variant="primary" busy={tracking.downloading} onclick={downloadLeap}>{m.track_leap_download()}</Button>
            {:else}
                <Button variant="primary" onclick={() => openPage(product)}>{m.app_update_open()}</Button>
            {/if}
        {/snippet}
    </Dialog>
{/if}

<style>
    .note {
        margin-top: var(--s-3);
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }
</style>
