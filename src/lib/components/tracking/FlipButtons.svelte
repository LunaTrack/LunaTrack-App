<script lang="ts">
    // Named by the mirror line: a vertical line swaps left and right, a horizontal one top and bottom. Lucide's flip-*-2
    // aliases point the other way round, so the plain names are used.
    import FlipHorizontal from '@lucide/svelte/icons/triangles-centerline-dashed-vertical'
    import FlipVertical from '@lucide/svelte/icons/triangles-centerline-dashed-horizontal'
    import { CP } from '$lib/components/settings/params'
    import { m } from '$lib/paraglide/messages'
    import { config } from '$lib/state/config.svelte'
    import { IconButton } from '$lib/ui'

    interface Props {
        /** Camera 0 to 2. */
        camera: number
        disabled: boolean
    }

    let { camera, disabled }: Props = $props()

    const store = config.capture

    // Nothing to read while no device is connected, the same as the panel. Acquiring again on reconnect loads the values.
    $effect(() => {
        if (disabled) return

        return store.acquire()
    })

    const flipX = $derived(store.numeric(CP.FLIP_X, camera) !== 0)
    const flipY = $derived(store.numeric(CP.FLIP_Y, camera) !== 0)

    /**
     * Turn a flip on or off. The picture changes at once, and the device keeps the new value as its boot default.
     *
     * @param param `FLIP_X` or `FLIP_Y`.
     * @param on Whether the flip is on now.
     */
    function flip(param: number, on: boolean) {
        store.setLive(camera, [{ param, target: camera, value: on ? 0 : 1 }])
        void store.save([{ param, target: camera }])
    }
</script>

<IconButton
    size="md"
    aria-label={m.config_flip_x()}
    aria-pressed={flipX}
    variant={flipX ? 'soft' : 'quiet'}
    {disabled}
    onclick={() => flip(CP.FLIP_X, flipX)}
>
    {#snippet children()}
        <FlipHorizontal size="1em" aria-hidden="true" />
    {/snippet}
</IconButton>

<IconButton
    size="md"
    aria-label={m.config_flip_y()}
    aria-pressed={flipY}
    variant={flipY ? 'soft' : 'quiet'}
    {disabled}
    onclick={() => flip(CP.FLIP_Y, flipY)}
>
    {#snippet children()}
        <FlipVertical size="1em" aria-hidden="true" />
    {/snippet}
</IconButton>
