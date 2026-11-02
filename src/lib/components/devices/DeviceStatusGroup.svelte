<script lang="ts">
    import { getStatus } from '$lib/api/commands'
    import type { StatusView } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureAvailability } from '$lib/state/reducer'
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
</script>

<section class="group">
    <header>
        <h3>{m.status_heading()}</h3>

        <Button size="sm" busy={action.pending} disabled={!available} onclick={read}>{m.status_read()}</Button>
    </header>

    {#if action.error}
        <p class="error" role="alert">{action.error}</p>
    {/if}

    {#if status !== null}
        <dl>
            <dt>{m.status_capture()}</dt>
            <dd>{captureLabel(status.capture)}</dd>

            <dt>{m.status_epoch()}</dt>
            <dd class="num">{status.epoch}</dd>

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

            <dt>{m.status_min_free_heap()}</dt>
            <dd class="num">{m.status_min_free_heap_value({ kib: Math.floor(status.minFreeHeap / 1024) })}</dd>
        </dl>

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
</section>

<style>
    .group {
        display: grid;
        gap: var(--s-3);
        padding-top: var(--s-4);
        border-top: 1px solid var(--twilight);
    }

    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: var(--s-2) var(--s-3);
    }

    h3 {
        color: var(--ink-dim);
        font-family: var(--font-body);
        font-size: var(--fs-sm);
        font-weight: 500;
        letter-spacing: 0;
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
