<script lang="ts">
    import Eye from '@lucide/svelte/icons/eye'
    import EyeOff from '@lucide/svelte/icons/eye-off'
    import { isEncryptionRefusedError, isInUseError, pair } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Button, Dialog, Field, TextInput } from '$lib/ui'

    interface Props {
        open: boolean
        deviceId: string
        deviceName: string
        /** The PC holding the device, if the refusal named it (unverified). */
        holder: string | null
    }

    let { open = $bindable(), deviceId, deviceName, holder }: Props = $props()

    const action = new Action()

    let key = $state('')
    let revealed = $state(false)
    let input = $state<HTMLInputElement>()

    // Set after an IN_USE refusal (another PC holds the device); the next submit, with the key typed again, takes the
    // device over. It stays set until the dialog closes, since the key is cleared after every attempt.
    let confirming = $state(false)

    // Set after the device answered without encryption, which turns the next submit into the choice to pair anyway.
    let plaintext = $state(false)

    // Every opening starts clean: no leftover key, error or takeover question from the last attempt.
    $effect(() => {
        if (!open) return

        key = ''
        revealed = false
        confirming = false
        plaintext = false
        action.error = null
    })

    // The key is the only thing to do here, so the cursor goes straight to it.
    $effect(() => {
        input?.focus()
    })

    async function submit(event: SubmitEvent) {
        event.preventDefault()

        const secret = key
        const takeover = confirming
        const allowPlaintext = plaintext

        // The secret is cleared whatever the outcome, so it does not linger in memory; the user retypes it on failure.
        key = ''

        const done = await action.run(async () => {
            await pair(deviceId, secret, takeover, allowPlaintext)

            return true
        })

        if (done) {
            open = false

            return
        }

        // Only the IN_USE refusal turns into the takeover question; a wrong key or a timeout shows as is.
        if (isInUseError(action.error)) {
            action.error = null
            confirming = true
        }

        if (isEncryptionRefusedError(action.error)) {
            action.error = null
            plaintext = true
        }

        input?.focus()
    }
</script>

<Dialog bind:open title={m.devices_pair_title({ name: deviceName })}>
    <form id="pair-form" onsubmit={submit} {@attach tourTarget('deviceKey')}>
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

    {#if confirming}
        <p class="confirm" {@attach tourTarget('deviceKeyNote')}>
            {holder === null ? m.devices_takeover_body() : m.devices_takeover_body_named({ holder })}
        </p>
    {/if}

    {#if plaintext}
        <p class="confirm" {@attach tourTarget('deviceKeyNote')}>{m.devices_pair_plaintext_body()}</p>
    {/if}

    {#snippet actions()}
        <Button onclick={() => (open = false)}>{m.common_cancel()}</Button>

        <Button
            type="submit"
            form="pair-form"
            variant="primary"
            busy={action.pending}
            disabled={key.length === 0}
            {@attach tourTarget('deviceKeySubmit')}
        >
            {#if confirming}
                {m.devices_takeover_confirm()}
            {:else if plaintext}
                {m.devices_pair_plaintext_submit()}
            {:else}
                {m.devices_pair_submit()}
            {/if}
        </Button>
    {/snippet}
</Dialog>

<style>
    .key {
        display: flex;
        gap: var(--s-2);
        width: 100%;
    }

    .confirm {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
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
            background-color var(--t-quick) var(--ease),
            color var(--t-quick) var(--ease);

        &:hover {
            background: var(--twilight-hi);
            color: var(--ink);
        }

        &[aria-pressed='true'] {
            color: var(--moon);
        }
    }
</style>
