<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { Button, Dialog } from '$lib/ui'

    interface Props {
        open: boolean
        deviceName: string
        /** The PC holding the device, from the refusal; unverified, so the body says so. Null when unknown. */
        holder: string | null
        onconfirm: () => void
    }

    let { open = $bindable(), deviceName, holder, onconfirm }: Props = $props()
</script>

<Dialog bind:open title={m.devices_takeover_title({ name: deviceName })}>
    <p>{holder === null ? m.devices_takeover_body() : m.devices_takeover_body_named({ holder })}</p>

    {#snippet actions()}
        <Button variant="quiet" onclick={() => (open = false)}>{m.common_cancel()}</Button>

        <Button
            variant="danger"
            onclick={() => {
                open = false
                onconfirm()
            }}
        >
            {m.devices_takeover_confirm()}
        </Button>
    {/snippet}
</Dialog>
