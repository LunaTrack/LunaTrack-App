<script lang="ts">
    import ParamRows from '$lib/components/settings/ParamRows.svelte'
    import { CP } from '$lib/components/settings/params'
    import { client } from '$lib/state/client.svelte'
    import { captureOf } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'

    interface Props {
        /** Camera 0 to 2. */
        camera: number
    }

    let { camera }: Props = $props()

    const store = config.capture
    const capture = $derived(captureOf(client.session))
</script>

<!-- The IR LED's brightness. It acts while it is dragged, and this PC keeps it for the device. The parent has the store. -->
<ParamRows
    domain="capture"
    {store}
    params={[CP.LED_DUTY]}
    target={() => camera}
    read={(param, target) => store.value(param, target)}
    write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
    {capture}
/>
