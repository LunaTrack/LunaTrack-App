<script lang="ts">
    import { m } from '$lib/paraglide/messages'
    import { Button, Dialog } from '$lib/ui'

    interface Props {
        open: boolean
        deviceName: string
        onconfirm: () => void
    }

    let { open = $bindable(), deviceName, onconfirm }: Props = $props()
</script>

<Dialog bind:open title={m.devices_forget_title({ name: deviceName })}>
    <p>{m.devices_forget_body()}</p>

    {#snippet actions()}
        <Button variant="quiet" onclick={() => (open = false)}>{m.common_cancel()}</Button>

        <Button
            variant="danger"
            onclick={() => {
                open = false
                onconfirm()
            }}
        >
            {m.devices_forget_confirm()}
        </Button>
    {/snippet}
</Dialog>
