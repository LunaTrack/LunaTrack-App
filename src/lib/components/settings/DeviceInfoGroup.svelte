<script lang="ts">
    import type { DeviceInfoView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import type { Action } from '$lib/state/action.svelte'
    import { settings } from '$lib/state/settings.svelte'
    import { formatUptime } from '$lib/state/update'
    import { Button } from '$lib/ui'
    import SettingGroup from './SettingGroup.svelte'
    import { faultText, resetText } from './updateText'

    let { info, load, refresh }: { info: DeviceInfoView | null; load: Action; refresh: () => void } = $props()

    const yes = (on: boolean) => (on ? m.device_info_yes() : m.device_info_no())

    /** The flags that are set, in words. */
    const logs = $derived.by(() => {
        if (info === null) return ''

        const set = [
            info.logArmed && m.device_info_log_armed(),
            info.logRecording && m.device_info_log_recording(),
            info.logStored && m.device_info_log_stored(),
            info.logFull && m.device_info_log_full(),
            info.logErasing && m.device_info_log_erasing()
        ].filter(Boolean)

        return set.length > 0 ? set.join(', ') : m.device_info_log_none()
    })
</script>

<SettingGroup title={m.device_info_group()}>
    {#if info !== null}
        <dl>
            <dt>{m.device_info_c5()}</dt>
            <dd class="mono">{info.c5Identity}</dd>
            <dt>{m.device_info_ag32()}</dt>
            <dd class="mono">{info.ag32Identity}</dd>
            <dt>{m.device_info_bitstream()}</dt>
            <dd class="mono">{info.bitstreamPrefix}</dd>
            <dt>{m.device_info_uptime()}</dt>
            <dd>{formatUptime(info.uptimeS)}</dd>
            <dt>{m.device_info_reset()}</dt>
            <dd>{resetText(info.resetReason)}</dd>
            <dt>{m.device_info_fault()}</dt>
            <dd>{faultText(info.lastFault)}, {m.device_info_fault_count({ count: info.faultCount })}</dd>
            <dt>{m.device_info_trial()}</dt>
            <dd>{yes(info.trial)}</dd>
            <dt>{m.device_info_rolled_back()}</dt>
            <dd>{yes(info.rolledBack)}</dd>
            {#if settings.value.developerMode}
                <dt>{m.device_info_ag32_boot()}</dt>
                <dd class="mono">{info.ag32BootId}, {m.device_info_uart({ version: info.uartVersion })}</dd>
                <dt>{m.device_info_boot()}</dt>
                <dd>{info.bootNumber}</dd>
                <dt>{m.device_info_programmed()}</dt>
                <dd>{yes(info.ag32Programmed)}</dd>
                <dt>{m.device_info_probe()}</dt>
                <dd>{yes(info.probeActive)}</dd>
                <dt>{m.device_info_logs()}</dt>
                <dd>{logs}</dd>
            {/if}
        </dl>
    {/if}

    {#if load.error !== null}
        <p class="error" role="alert">{load.error}</p>
    {/if}

    <div>
        <Button variant="secondary" size="sm" disabled={load.pending} onclick={refresh}>{m.device_info_refresh()}</Button>
    </div>
</SettingGroup>

<style>
    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-2) var(--s-6);
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        margin: 0;
        overflow-wrap: anywhere;
    }

    .mono {
        font-family: var(--font-code);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
