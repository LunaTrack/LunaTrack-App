<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf, TARGET_GLOBAL } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'
    import { couldAsk, policyBlock, policyStep, type PolicyBlock } from '$lib/state/encryption'
    import { encryption } from '$lib/state/encryption.svelte'
    import { update } from '$lib/state/update.svelte'
    import { Badge, Button, Dialog, Segmented } from '$lib/ui'
    import { DP } from './params'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    const deviceId = $derived(client.session?.deviceId ?? null)
    const device = $derived(client.devices.find(d => d.deviceId === deviceId))
    const value = $derived(config.device.value(DP.DATA_ENCRYPTION, TARGET_GLOBAL))
    const policy = $derived(typeof value === 'number' ? value : null)
    const outcome = $derived(encryption.outcomeOf(deviceId))
    const error = $derived(encryption.errorOf(deviceId))
    const connected = $derived(captureOf(client.session) !== null)
    const block = $derived(policyBlock({ policy, pending: encryption.pending, updating: update.active, connected }))

    const options = [
        { value: '0', label: m.encryption_off() },
        { value: '1', label: m.encryption_allowed() },
        { value: '2', label: m.encryption_always() }
    ]

    // The lowered policy waiting for the user's answer.
    let lowering = $state<number | null>(null)
    let confirmOpen = $state(false)

    /** What holds the control, in words. */
    function blockText(reason: PolicyBlock): string {
        switch (reason) {
            case 'updating':
                return m.encryption_block_updating()
            case 'changing':
                return m.encryption_block_changing()
            case 'connection':
                return m.encryption_block_connection()
            case 'unread':
                return m.encryption_block_unread()
        }
    }

    function apply(next: number, loweringConfirmed = false) {
        if (deviceId !== null) void encryption.apply(deviceId, next, loweringConfirmed)
    }

    function choose(next: number) {
        if (policy === null) return

        const step = policyStep(next, policy)

        if (step === 'apply') {
            apply(next)
        } else if (step !== 'none') {
            lowering = next
            confirmOpen = true
        }
    }
</script>

<SettingGroup title={m.config_encryption()}>
    <SettingRow label={m.encryption_policy()} hint={block !== null ? blockText(block) : m.encryption_policy_hint()}>
        {#snippet children()}
            {#if block === 'unread'}
                <Button size="sm" onclick={() => config.device.load()}>{m.encryption_read_again()}</Button>
            {/if}

            <Segmented
                bind:value={() => String(policy ?? ''), next => choose(Number(next))}
                {options}
                disabled={block !== null}
                aria-label={m.encryption_policy()}
            />
        {/snippet}
    </SettingRow>

    <SettingRow label={m.encryption_this_connection()}>
        {#snippet children()}
            {#if connected}
                {#if client.session?.encrypted}
                    <Badge tone="ok">{m.status_encrypted()}</Badge>
                {:else}
                    <Badge tone="warn">{m.status_not_encrypted()}</Badge>
                {/if}
            {/if}
        {/snippet}
    </SettingRow>

    {#if policy !== null && device !== undefined && couldAsk(policy, device.encryptData)}
        <SettingRow label={m.encryption_not_asking()}>
            {#snippet children()}
                <Button size="sm" busy={encryption.pending} disabled={update.active || !connected} onclick={() => apply(policy)}>
                    {m.encryption_ask()}
                </Button>
            {/snippet}
        </SettingRow>
    {/if}

    {#if error}
        <p class="error" role="alert">{error}</p>
    {:else if outcome?.reconnectError}
        <p class="error" role="alert">{m.encryption_reconnect_failed({ error: outcome.reconnectError })}</p>
    {:else if outcome?.nextConnection}
        <p class="note" role="status">{m.encryption_next_connection()}</p>
    {:else if outcome?.reconnected}
        <p class="note" role="status">{m.encryption_reconnected()}</p>
    {/if}
</SettingGroup>

<Dialog bind:open={confirmOpen} title={lowering === 0 ? m.encryption_off_title() : m.encryption_allow_title()}>
    <p>{lowering === 0 ? m.encryption_off_body() : m.encryption_allow_body()}</p>

    {#snippet actions()}
        <Button onclick={() => (confirmOpen = false)}>{m.common_cancel()}</Button>

        <Button
            variant="danger"
            onclick={() => {
                confirmOpen = false

                if (lowering !== null) apply(lowering, true)
            }}
        >
            {lowering === 0 ? m.encryption_off_confirm() : m.encryption_allow_confirm()}
        </Button>
    {/snippet}
</Dialog>

<style>
    .note {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }
</style>
