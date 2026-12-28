<script lang="ts">
    import { openLink } from '$lib/links'
    import { m } from '$lib/paraglide/messages'
    import { app } from '$lib/state/app.svelte'
    import { RELEASE_PAGE } from '$lib/state/appUpdate'
    import { appUpdate } from '$lib/state/appUpdate.svelte'
    import { calibration } from '$lib/state/calibration.svelte'
    import { firstRun } from '$lib/state/firstRun.svelte'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { Button, Dialog } from '$lib/ui'

    // It waits for whatever leads the user through something, which a dialog would interrupt
    const occupied = $derived(firstRun.open || tutorial.running || tutorial.settingUp || calibration.job !== null)

    function download() {
        appUpdate.dismiss()
        void openLink(RELEASE_PAGE)
    }
</script>

{#if appUpdate.popup && appUpdate.newer !== null && !occupied}
    <Dialog bind:open={() => true, open => !open && appUpdate.dismiss()} title={m.app_update_title()}>
        <p>{m.app_update_text({ current: app.buildInfo?.version ?? '-', latest: appUpdate.newer })}</p>
        <p class="note">{m.app_update_note()}</p>

        {#snippet actions()}
            <Button onclick={() => appUpdate.dismiss()}>{m.app_update_later()}</Button>
            <Button variant="primary" onclick={download}>{m.app_update_open()}</Button>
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
