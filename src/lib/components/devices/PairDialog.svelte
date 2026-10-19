<script lang="ts">
    import Eye from '@lucide/svelte/icons/eye'
    import EyeOff from '@lucide/svelte/icons/eye-off'
    import { pair } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { Button, Dialog, Field, TextInput } from '$lib/ui'

    interface Props {
        open: boolean
        deviceId: string
        deviceName: string
    }

    let { open = $bindable(), deviceId, deviceName }: Props = $props()

    const action = new Action()

    let key = $state('')
    let revealed = $state(false)
    let input = $state<HTMLInputElement>()

    // Every opening starts clean: no leftover key or error from the last attempt.
    $effect(() => {
        if (!open) return

        key = ''
        revealed = false
        action.error = null
    })

    // The key is the only thing to do here, so the cursor goes straight to it.
    $effect(() => {
        input?.focus()
    })

    async function submit(event: SubmitEvent) {
        event.preventDefault()

        const secret = key

        // The secret is cleared whatever the outcome, so it does not linger in memory; the user retypes it on failure.
        key = ''

        const done = await action.run(async () => {
            await pair(deviceId, secret)

            return true
        })

        if (done) open = false
        else input?.focus()
    }
</script>

<Dialog bind:open title={m.devices_pair_title({ name: deviceName })}>
    <form id="pair-form" onsubmit={submit}>
        <Field label={m.devices_pair_key_label()} hint={m.devices_pair_key_hint()} error={action.error}>
            {#snippet children({ id })}
                <div class="key">
                    <TextInput
                        {id}
                        bind:ref={input}
                        bind:value={key}
                        type={revealed ? 'text' : 'password'}
                        autocomplete="off"
                        spellcheck="false"
                    />

                    <button
                        type="button"
                        class="reveal"
                        aria-pressed={revealed}
                        aria-label={m.devices_pair_show_key()}
                        onclick={() => (revealed = !revealed)}
                    >
                        {#if revealed}
                            <EyeOff size="1.1em" aria-hidden="true" />
                        {:else}
                            <Eye size="1.1em" aria-hidden="true" />
                        {/if}
                    </button>
                </div>
            {/snippet}
        </Field>
    </form>

    {#snippet actions()}
        <Button variant="quiet" onclick={() => (open = false)}>{m.common_cancel()}</Button>

        <Button type="submit" form="pair-form" variant="primary" busy={action.pending} disabled={key.length === 0}>
            {m.devices_pair_submit()}
        </Button>
    {/snippet}
</Dialog>

<style>
    .key {
        display: flex;
        gap: var(--s-2);
        width: 100%;
    }

    .reveal {
        display: grid;
        place-items: center;
        flex: none;
        width: 2.4rem;
        border: 0;
        border-radius: var(--r-control);
        background: var(--twilight);
        color: var(--ink-dim);
        transition:
            background-color 120ms var(--ease),
            color 120ms var(--ease);

        &:hover {
            background: var(--twilight-hi);
            color: var(--ink);
        }

        &[aria-pressed='true'] {
            color: var(--moon);
        }
    }
</style>
