<script lang="ts">
    import { onMount } from 'svelte'
    import { setVrTest } from '$lib/api/commands'
    import type { VrTest } from '$lib/api/types'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { vr } from '$lib/state/vr.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { Badge, Button, Segmented } from '$lib/ui'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    interface Props {
        /** Developer mode: only the test overlay, since the connection lives in General. */
        test?: boolean
    }

    let { test = false }: Props = $props()

    const action = new Action()

    const status = $derived(vr.status)
    const ipd = $derived(status?.ipdMm == null ? '-' : m.vr_ipd_value({ mm: status.ipdMm.toFixed(1) }))

    // While disconnected the hint says what happens next: it connects by itself, or the user turned that off
    const hint = $derived(status?.connected ? m.vr_state_hint() : status?.autoConnect ? m.vr_auto_hint() : m.vr_connect_hint())

    onMount(() => vr.use())

    async function toggle() {
        const error = status?.connected ? await vr.disconnect() : await vr.connect()

        if (error) toasts.error(error)
    }

    async function chooseTest(next: string) {
        const result = await action.runToast(() => setVrTest(next as VrTest))

        if (result) vr.status = result
    }
</script>

<SettingGroup title={test ? m.vr_test_heading() : m.vr_heading()}>
    {#if status?.runtime === 'missing'}
        <SettingBlock>
            <p class="note">{m.vr_missing()}</p>
        </SettingBlock>
    {:else if status?.runtime === 'unsupported'}
        <SettingBlock>
            <p class="note">{m.vr_unsupported()}</p>
        </SettingBlock>
    {:else if status && test}
        <SettingRow label={m.vr_test()} hint={status.connected ? m.vr_test_hint() : m.vr_test_needs()}>
            {#snippet children()}
                <Segmented
                    bind:value={() => status?.test ?? 'off', chooseTest}
                    aria-label={m.vr_test()}
                    disabled={action.pending || !status?.connected}
                    options={[
                        { value: 'off', label: m.vr_test_off() },
                        { value: 'center', label: m.vr_test_center() },
                        { value: 'grid', label: m.vr_test_grid() }
                    ]}
                />
            {/snippet}
        </SettingRow>
    {:else if status}
        <!-- The state and the button that changes it are one setting -->
        <SettingBlock>
            <SettingRow label={m.vr_state()} {hint}>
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
                <Button busy={vr.connecting} onclick={toggle}>
                    {status.connected ? m.vr_disconnect() : m.vr_connect()}
                </Button>
            </div>

            {#if status.error}
                <p class="error" transition:reveal>{status.error}</p>
            {/if}
        </SettingBlock>

        {#if status.connected}
            <div class="setting" transition:reveal>
                <SettingRow label={m.vr_ipd()}>
                    {#snippet children()}
                        <span class="num">{ipd}</span>
                    {/snippet}
                </SettingRow>
            </div>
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
