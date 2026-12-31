<script lang="ts">
    import type { DeviceInfoView } from '$lib/api/types'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf } from '$lib/state/config'
    import { releases } from '$lib/state/releases.svelte'
    import { updateCancellable, updateOutcome, updateShare, updateWarning } from '$lib/state/update'
    import { update } from '$lib/state/update.svelte'
    import { Button, Panel } from '$lib/ui'
    import ReleaseRow from './ReleaseRow.svelte'
    import SettingRow from './SettingRow.svelte'
    import { megabytes, updatePhaseText } from './updateText'

    let { info }: { info: DeviceInfoView | null } = $props()

    const capture = $derived(captureOf(client.session))
    const stopped = $derived(capture === 'stopped')
    const share = $derived(updateShare(update.phase))
    const warning = $derived(update.file !== null && info !== null ? updateWarning(update.file.identity, info.c5Identity) : null)

    // How an update ended is the popup's to say.
    const shown = $derived(update.phase === null || updateOutcome(update.phase) !== null ? null : updatePhaseText(update.phase))
</script>

<Panel>
    {#snippet heading()}{m.update_group()}{/snippet}

    {#if releases.newer.firmware !== null && !update.active}
        <div transition:reveal><ReleaseRow product="firmware" /></div>
    {/if}

    <SettingRow
        label={m.update_file()}
        hint={update.file === null
            ? m.update_file_hint()
            : `${update.file.name}, ${megabytes(update.file.bytes)} MB, ${update.file.identity}`}
    >
        {#snippet children()}
            <Button variant="secondary" disabled={update.choosing || update.active} onclick={() => update.choose()}>
                {m.update_choose()}
            </Button>
        {/snippet}
    </SettingRow>

    {#if update.fileError !== null}
        <p class="error" role="alert" transition:reveal>{update.fileError}</p>
    {/if}

    {#if warning !== null && !update.active}
        <p class="warning" transition:reveal>{warning === 'sameBuild' ? m.update_warning_same() : m.update_warning_older()}</p>
    {/if}

    <div class="buttons">
        <Button
            variant="primary"
            disabled={update.file === null || !stopped || update.active || update.choosing}
            onclick={() => update.start()}
        >
            {m.update_start()}
        </Button>

        {#if updateCancellable(update.phase)}
            <Button variant="secondary" onclick={() => update.cancel()}>{m.update_cancel()}</Button>
        {/if}

        {#if capture !== null && !stopped && !update.active}
            <span class="note">{m.update_stop_capture()}</span>
        {/if}
    </div>

    {#if shown !== null}
        <div class="status" role="status" transition:reveal>
            <div class="line">
                <span>{shown}</span>

                {#if !update.active}
                    <Button variant="quiet" size="sm" onclick={() => update.dismiss()}>{m.config_band_dismiss()}</Button>
                {/if}
            </div>

            {#if share !== null}
                <div class="bar"><div class="fill" style:width="{share * 100}%"></div></div>
            {/if}
        </div>
    {/if}
</Panel>

<style>
    .buttons {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-2);
    }

    .note {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .warning {
        color: var(--warn);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    .status {
        display: grid;
        gap: var(--s-2);
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-control);
        background: var(--twilight);
        font-size: var(--fs-sm);
        overflow-wrap: anywhere;
    }

    .line {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-3);
    }

    .bar {
        height: 0.375rem;
        overflow: hidden;
        border-radius: var(--r-pill);
        background: var(--void);
    }

    .fill {
        height: 100%;
        background: var(--star-deep);
        transition: width var(--t-mid) var(--ease);
    }
</style>
