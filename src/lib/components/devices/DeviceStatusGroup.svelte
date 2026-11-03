<script lang="ts">
    import { untrack } from 'svelte'
    import { getStatus } from '$lib/api/commands'
    import type { StatusView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureAvailability } from '$lib/state/reducer'
    import { settings } from '$lib/state/settings.svelte'
    import { cameraStatusLabel, captureLabel } from '$lib/state/status'
    import { Button, Collapsible } from '$lib/ui'

    const action = new Action()

    let status = $state<StatusView | null>(null)

    const available = $derived(captureAvailability(client.session?.state ?? null).status)

    // Rows of the collapsed counters, in the order of the spec.
    const counters = $derived.by(() => {
        if (status === null) return []

        const c = status.counters

        return [
            [m.status_counter_forwarded(), c.forwarded],
            [m.status_counter_dropped(), c.dropped],
            [m.status_counter_send_retries(), c.sendRetries],
            [m.status_counter_ready_low(), c.readyLow],
            [m.status_counter_uart_errors(), c.uartErrors],
            [m.status_counter_ag32_records_sent(), c.ag32RecordsSent],
            [m.status_counter_ag32_spi_errors(), c.ag32SpiErrors],
            [m.status_counter_ag32_source_overruns(), c.ag32SourceOverruns],
            [m.status_counter_ag32_queue_overruns(), c.ag32QueueOverruns],
            [m.status_counter_ag32_crc_errors(), c.ag32CrcErrors],
            [m.status_counter_ag32_dma_errors(), c.ag32DmaErrors],
            [m.status_counter_ag32_control_errors(), c.ag32ControlErrors]
        ] as const
    })

    async function read() {
        const result = await action.run(getStatus)
        if (result !== undefined) status = result
    }

    // Untracked: what the read itself changes must not start the next one.
    $effect(() => {
        if (available) untrack(() => void read())
    })
</script>

<div class="group">
    <div class="actions">
        <Button size="sm" busy={action.pending} disabled={!available} onclick={read}>{m.status_read()}</Button>
    </div>

    {#if action.error}
        <p class="error" role="alert">{action.error}</p>
    {/if}

    {#if status !== null}
        <dl>
            <dt>{m.status_capture()}</dt>
            <dd>{captureLabel(status.capture)}</dd>

            <dt>{m.status_encryption()}</dt>
            <dd>{status.encrypted ? m.status_encrypted() : m.status_not_encrypted()}</dd>

            {#each status.cameras as camera, index (index)}
                <dt>{m.tracking_camera_number({ number: index + 1 })}</dt>
                <dd>{cameraStatusLabel(camera)}</dd>
            {/each}

            <dt>{m.status_wifi_signal()}</dt>
            <dd class="num">{m.status_wifi_signal_value({ dbm: status.rssiDbm })}</dd>

            <dt>{m.status_wifi_link()}</dt>
            <dd class="num">{m.status_wifi_link_value({ channel: status.channel, phy: status.phy })}</dd>

            {#if settings.value.developerMode}
                <dt>{m.status_epoch()}</dt>
                <dd class="num">{status.epoch}</dd>

                <dt>{m.status_min_free_heap()}</dt>
                <dd class="num">{m.status_min_free_heap_value({ kib: Math.floor(status.minFreeHeap / 1024) })}</dd>
            {/if}
        </dl>

        {#if settings.value.developerMode}
            <Collapsible>
                {#snippet title()}{m.status_counters()}{/snippet}

                <dl>
                    {#each counters as [label, value] (label)}
                        <dt>{label}</dt>
                        <dd class="num">{value}</dd>
                    {/each}
                </dl>
            </Collapsible>
        {/if}
    {/if}
</div>

<style>
    .group {
        display: grid;
        gap: var(--s-3);
    }

    .actions {
        display: flex;
        justify-content: flex-end;
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-2) var(--s-4);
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
</style>
