<script lang="ts">
    import type { DeviceInfoView, UpdatePhase } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf } from '$lib/state/config'
    import { updateCancellable, updateShare, updateWarning } from '$lib/state/update'
    import { update } from '$lib/state/update.svelte'
    import { Button } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'
    import { updateErrorText } from './updateText'

    let { info }: { info: DeviceInfoView | null } = $props()

    const capture = $derived(captureOf(client.session))
    const stopped = $derived(capture === 'stopped')
    const share = $derived(updateShare(update.phase))
    const warning = $derived(update.file !== null && info !== null ? updateWarning(update.file.identity, info.c5Identity) : null)

    /** A size in MB, which is how firmware images are talked about. */
    const megabytes = (bytes: number) => (bytes / (1024 * 1024)).toFixed(2)

    /** What a phase says, and whether it went wrong. */
    function describe(phase: UpdatePhase): { text: string; bad: boolean } {
        switch (phase.kind) {
            case 'sending':
                return { text: m.update_phase_sending(), bad: false }
            case 'receiving':
                return {
                    text: m.update_phase_receiving({ received: megabytes(phase.received), total: megabytes(phase.total) }),
                    bad: false
                }
            case 'verifying':
                return { text: m.update_phase_verifying(), bad: false }
            case 'restarting':
                return { text: m.update_phase_restarting(), bad: false }
            case 'selfTest':
                return { text: m.update_phase_self_test(), bad: false }
            case 'confirmed':
                return { text: m.update_phase_confirmed({ before: phase.before, after: phase.after }), bad: false }
            case 'rolledBack':
                return { text: m.update_phase_rolled_back({ why: updateErrorText(phase.error, phase.detail) }), bad: true }
            case 'cancelled':
                return { text: m.update_phase_cancelled(), bad: false }
            case 'held':
                return { text: m.update_phase_held(), bad: true }
            case 'noOutcome':
                return { text: m.update_phase_no_outcome(), bad: true }
            case 'failed':
                if (phase.reason === 'INVALID_STATE') return { text: m.update_refused_state(), bad: true }
                if (phase.reason === 'UPDATE_ACTIVE') return { text: m.update_refused_active(), bad: true }
                if (phase.reason === 'INVALID_PARAM') return { text: m.update_refused_size(), bad: true }

                return {
                    text: m.update_phase_failed({ why: phase.error !== null ? updateErrorText(phase.error, 0xff) : phase.text }),
                    bad: true
                }
        }
    }

    const shown = $derived(update.phase === null ? null : describe(update.phase))
</script>

<SettingGroup title={m.update_group()}>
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
        <p class="error" role="alert">{update.fileError}</p>
    {/if}

    {#if warning !== null && !update.active}
        <p class="warning">{warning === 'sameBuild' ? m.update_warning_same() : m.update_warning_older()}</p>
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
        <div class="status" class:bad={shown.bad} role="status">
            <div class="line">
                <span>{shown.text}</span>

                {#if !update.active}
                    <Button variant="quiet" size="sm" onclick={() => update.dismiss()}>{m.config_band_dismiss()}</Button>
                {/if}
            </div>

            {#if share !== null}
                <div class="bar"><div class="fill" style:width="{share * 100}%"></div></div>
            {/if}
        </div>
    {/if}
</SettingGroup>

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

        &.bad {
            color: var(--warn);
        }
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
        background: var(--star);
    }
</style>
