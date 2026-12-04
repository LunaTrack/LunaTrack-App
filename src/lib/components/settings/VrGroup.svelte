<script lang="ts">
    import { onMount } from 'svelte'
    import { connectVr, disconnectVr, getVrStatus, setVrTest } from '$lib/api/commands'
    import type { VrStatus, VrTest } from '$lib/api/types'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { Badge, Button, Segmented } from '$lib/ui'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    /** How often the status is read again, so a SteamVR that closes shows here. */
    const REFRESH_MS = 1000

    const action = new Action()

    let status = $state<VrStatus | null>(null)

    const ipd = $derived(status?.ipdMm == null ? '-' : m.vr_ipd_value({ mm: status.ipdMm.toFixed(1) }))

    async function refresh() {
        try {
            status = await getVrStatus()
        } catch {
            // The next refresh tries again.
        }
    }

    onMount(() => {
        void refresh()
        const timer = setInterval(() => void refresh(), REFRESH_MS)

        return () => clearInterval(timer)
    })

    async function run(fn: () => Promise<VrStatus>) {
        const next = await action.runToast(fn)
        if (next) status = next
    }

    function chooseTest(test: string) {
        void run(() => setVrTest(test as VrTest))
    }
</script>

<SettingGroup title={m.vr_heading()}>
    {#if status?.runtime === 'missing'}
        <SettingBlock>
            <p class="note">{m.vr_missing()}</p>
        </SettingBlock>
    {:else if status?.runtime === 'unsupported'}
        <SettingBlock>
            <p class="note">{m.vr_unsupported()}</p>
        </SettingBlock>
    {:else if status}
        <!-- The state and the button that changes it are one setting -->
        <SettingBlock>
            <SettingRow label={m.vr_state()} hint={status.connected ? m.vr_state_hint() : m.vr_connect_hint()}>
                {#snippet children()}
                    {#if status?.connected}
                        <Badge tone="ok">{m.vr_connected()}</Badge>
                    {:else if status && !status.hmdPresent}
                        <Badge tone="warn">{m.vr_no_hmd()}</Badge>
                    {:else}
                        <Badge tone="neutral">{m.vr_disconnected()}</Badge>
                    {/if}
                {/snippet}
            </SettingRow>

            <div class="buttons">
                {#if status.connected}
                    <Button busy={action.pending} onclick={() => run(disconnectVr)}>{m.vr_disconnect()}</Button>
                {:else}
                    <Button busy={action.pending} onclick={() => run(connectVr)}>{m.vr_connect()}</Button>
                {/if}
            </div>

            {#if status.error}
                <p class="error">{status.error}</p>
            {/if}
        </SettingBlock>

        {#if status.connected}
            <SettingRow label={m.vr_ipd()}>
                {#snippet children()}
                    <span class="num">{ipd}</span>
                {/snippet}
            </SettingRow>

            <SettingRow label={m.vr_test()} hint={m.vr_test_hint()}>
                {#snippet children()}
                    <Segmented
                        bind:value={() => status?.test ?? 'off', chooseTest}
                        aria-label={m.vr_test()}
                        disabled={action.pending}
                        options={[
                            { value: 'off', label: m.vr_test_off() },
                            { value: 'center', label: m.vr_test_center() },
                            { value: 'grid', label: m.vr_test_grid() }
                        ]}
                    />
                {/snippet}
            </SettingRow>
        {/if}
    {/if}
</SettingGroup>

<style>
    .note {
        color: var(--ink-dim);
    }

    .buttons {
        display: flex;
        gap: var(--s-2);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
        user-select: text;
    }
</style>
