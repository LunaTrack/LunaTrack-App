<script lang="ts">
    import Lightbulb from '@lucide/svelte/icons/lightbulb'
    import LightbulbOff from '@lucide/svelte/icons/lightbulb-off'
    import { Popover } from 'bits-ui'
    import ParamRows from '$lib/components/settings/ParamRows.svelte'
    import { CP } from '$lib/components/settings/params'
    import { m } from '$lib/paraglide/messages'
    import { client } from '$lib/state/client.svelte'
    import { captureOf } from '$lib/state/config'
    import { config } from '$lib/state/config.svelte'
    import { IconButton } from '$lib/ui'

    interface Props {
        /** Camera 0 to 2. */
        camera: number
        disabled: boolean
    }

    let { camera, disabled }: Props = $props()

    const store = config.capture
    const capture = $derived(captureOf(client.session))
    const duty = $derived(store.numeric(CP.LED_DUTY, camera))

    let open = $state(false)

    // The duty when the popover opened. Closing writes the duty only when the slider moved since then.
    let dutyOnOpen = 0

    // Nothing to read while no device is connected, the same as the panel.
    $effect(() => {
        if (disabled) return

        return store.acquire()
    })

    /**
     * Open or close the popover. Closing saves the duty if it changed, so the device keeps it as its boot default.
     *
     * @param next Whether the popover is open now.
     */
    function openChange(next: boolean) {
        if (next) {
            dutyOnOpen = duty
            open = true

            return
        }

        open = false

        if (duty !== dutyOnOpen) void store.save([{ param: CP.LED_DUTY, target: camera }])
    }
</script>

<Popover.Root {open} onOpenChange={openChange}>
    <Popover.Trigger>
        {#snippet child({ props })}
            <IconButton {...props} size="md" aria-label={m.config_led_duty()} variant={duty !== 0 ? 'soft' : 'quiet'} {disabled}>
                {#snippet children()}
                    {#if duty === 0}
                        <LightbulbOff size="1em" aria-hidden="true" />
                    {:else}
                        <Lightbulb size="1em" aria-hidden="true" />
                    {/if}
                {/snippet}
            </IconButton>
        {/snippet}
    </Popover.Trigger>

    <Popover.Portal>
        <Popover.Content class="lt-popover" align="end" sideOffset={6}>
            <div class="rows">
                <ParamRows
                    domain="capture"
                    {store}
                    params={[CP.LED_DUTY]}
                    target={() => camera}
                    read={(param, target) => store.value(param, target)}
                    write={(param, target, value) => store.setLive(target, [{ param, target, value }])}
                    {capture}
                />
            </div>
        </Popover.Content>
    </Popover.Portal>
</Popover.Root>

<style>
    /* A floating surface, so it carries the one level of depth; the slider's own width comes from its row */
    :global(.lt-popover) {
        z-index: 50;
        width: min(22rem, calc(100vw - 2 * var(--s-4)));
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-panel);
        background: var(--dusk);
        box-shadow: var(--lift);
        color: var(--ink);
    }

    .rows {
        display: grid;
        gap: var(--s-3);
    }
</style>
