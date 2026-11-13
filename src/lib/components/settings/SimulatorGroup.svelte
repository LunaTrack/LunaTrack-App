<script lang="ts">
    import Check from '@lucide/svelte/icons/check'
    import Copy from '@lucide/svelte/icons/copy'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { sim } from '$lib/state/sim.svelte'
    import { toasts } from '$lib/state/toast.svelte'
    import { Badge, Button, Field, IconButton, TextInput } from '$lib/ui'
    import SettingBlock from './SettingBlock.svelte'
    import SettingGroup from './SettingGroup.svelte'
    import SettingRow from './SettingRow.svelte'

    const action = new Action()

    let keyInput = $state('')
    let copied = $state(false)

    async function start() {
        await action.runToast(() => sim.start(keyInput.trim() === '' ? null : keyInput))
        copied = false
    }

    async function copyKey() {
        if (!sim.started) return

        try {
            await navigator.clipboard.writeText(sim.started.key)
            copied = true
        } catch {
            toasts.error(m.sim_copy_failed())
        }
    }
</script>

<SettingGroup title={m.sim_heading()}>
    <!-- The state, the key typed to start it, and the button that starts or stops it are one setting -->
    <SettingBlock>
        <SettingRow label={m.sim_state()} hint={sim.started ? m.sim_running_hint() : m.sim_stopped_hint()}>
            {#snippet children()}
                <Badge tone={sim.started ? 'ok' : 'neutral'}>{sim.started ? m.sim_running() : m.sim_stopped()}</Badge>
            {/snippet}
        </SettingRow>

        {#if !sim.started}
            <div class="key">
                <Field label={m.sim_key_label()} hint={m.sim_key_hint()}>
                    {#snippet children({ id })}
                        <TextInput {id} bind:value={keyInput} autocomplete="off" spellcheck="false" />
                    {/snippet}
                </Field>
            </div>
        {/if}

        <div class="buttons">
            {#if sim.started}
                <Button busy={action.pending} onclick={() => action.runToast(() => sim.stop())}>{m.sim_stop()}</Button>
            {:else}
                <Button busy={action.pending} onclick={start}>{m.sim_start()}</Button>
            {/if}
        </div>
    </SettingBlock>

    {#if sim.started}
        <SettingBlock>
            <dl>
                <dt>{m.sim_key()}</dt>
                <dd class="code">
                    {sim.started.key}
                    <IconButton size="sm" variant="soft" aria-label={copied ? m.sim_copied() : m.sim_copy()} onclick={copyKey}>
                        {#if copied}
                            <Check size="1em" aria-hidden="true" />
                        {:else}
                            <Copy size="1em" aria-hidden="true" />
                        {/if}
                    </IconButton>
                </dd>

                <dt>{m.sim_control_address()}</dt>
                <dd class="code">{sim.started.controlAddr}</dd>
            </dl>

            <p class="hint">{m.sim_pair_hint()}</p>
        </SettingBlock>
    {/if}
</SettingGroup>

<style>
    .key {
        max-width: 24rem;
    }

    .buttons {
        display: flex;
        gap: var(--s-2);
    }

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

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }
</style>
