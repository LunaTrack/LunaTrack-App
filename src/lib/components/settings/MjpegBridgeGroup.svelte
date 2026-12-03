<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import Copy from '@lucide/svelte/icons/copy'
    import { onMount } from 'svelte'
    import { getMjpegBridge, setMjpegBridge } from '$lib/api/commands'
    import type { BridgeStatus } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { IconButton, NumberStepper, Switch } from '$lib/ui'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    /** How often the reader count is read while this group is open. */
    const POLL_MS = 1000

    const action = new Action()
    const cameraNames = [m.bridge_left(), m.bridge_right(), m.bridge_face()]

    let status = $state.raw<BridgeStatus | null>(null)
    let copiedUrl = $state<string | null>(null)

    // The bridge lives in the backend, so the group reads it on open and keeps the reader count fresh
    onMount(() => {
        void refresh()
        const timer = setInterval(() => void refresh(), POLL_MS)

        return () => clearInterval(timer)
    })

    async function refresh() {
        // A switch in flight answers with the new status itself; a poll now could show the old one
        if (action.pending) return

        // The status can't fail on its own, and a toast every second would bury the real error, so a failed read waits for the next
        status = await getMjpegBridge().catch(() => status)
    }

    async function apply(enabled: boolean, port: number) {
        const next = await action.runToast(() => setMjpegBridge(enabled, port))

        // A refused start leaves the bridge as it was, so the switch goes back too
        status = next ?? (await getMjpegBridge().catch(() => status))
    }

    // A new port while running moves the streams at once; while stopped it is only kept for the next start
    function setPort(port: number) {
        if (!status) return

        if (status.running) void apply(true, port)
        else status = { ...status, port }
    }

    async function copy(url: string) {
        try {
            await navigator.clipboard.writeText(url)
            copiedUrl = url
        } catch {
            toasts.error(m.bridge_copy_failed())
        }
    }
</script>

<SettingGroup title={m.bridge_heading()}>
    {#if status}
        {@const current = status}

        <SettingRow label={m.bridge_enable()} hint={m.bridge_enable_hint()}>
            {#snippet children({ labelId })}
                <Switch
                    checked={current.running}
                    disabled={action.pending}
                    aria-labelledby={labelId}
                    onCheckedChange={enabled => void apply(enabled, current.port)}
                />
            {/snippet}
        </SettingRow>

        <SettingRow label={m.bridge_port()} hint={m.bridge_port_hint()}>
            {#snippet children()}
                <NumberStepper
                    value={current.port}
                    min={1}
                    max={65535}
                    step={1}
                    disabled={action.pending}
                    aria-label={m.bridge_port()}
                    decreaseLabel={m.calib_step_decrease()}
                    increaseLabel={m.calib_step_increase()}
                    onCommit={setPort}
                />
            {/snippet}
        </SettingRow>

        {#if current.running}
            <SettingBlock>
                <dl>
                    {#each current.urls as url, index (url)}
                        <dt>{cameraNames[index]}</dt>
                        <dd>
                            <span class="code">{url}</span>
                            <IconButton
                                size="sm"
                                variant="soft"
                                aria-label={copiedUrl === url ? m.bridge_copied() : m.bridge_copy()}
                                onclick={() => copy(url)}
                            >
                                {#if copiedUrl === url}
                                    <Check size="1em" aria-hidden="true" />
                                {:else}
                                    <Copy size="1em" aria-hidden="true" />
                                {/if}
                            </IconButton>
                            <span class="rate num">
                                {m.bridge_rates({
                                    input: (current.inputFps[index] ?? 0).toFixed(1),
                                    sent: (current.sentFps[index] ?? 0).toFixed(1)
                                })}
                            </span>
                        </dd>
                    {/each}
                </dl>

                <p class="status" role="status">{m.bridge_clients({ count: current.clients })}</p>
            </SettingBlock>
        {/if}
    {/if}
</SettingGroup>

<style>
    dl {
        display: grid;
        grid-template-columns: max-content minmax(0, 1fr);
        gap: var(--s-2) var(--s-4);
        align-items: center;
        margin: 0;
        font-size: var(--fs-sm);
    }

    dt {
        color: var(--ink-dim);
    }

    dd {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        margin: 0;
    }

    .code {
        font-family: var(--font-code);
        user-select: text;
        overflow-wrap: anywhere;
    }

    .rate {
        color: var(--ink-dim);
    }

    .status {
        margin: var(--s-2) 0 0;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }
</style>
