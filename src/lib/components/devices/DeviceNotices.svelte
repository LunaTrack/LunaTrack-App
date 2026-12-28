<script lang="ts">
    import CircleCheck from '@lucide/svelte/icons/circle-check'
    import Info from '@lucide/svelte/icons/info'
    import TriangleAlert from '@lucide/svelte/icons/triangle-alert'
    import Wifi from '@lucide/svelte/icons/wifi'
    import type { DeviceView } from '$lib/api/types'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { bandWatch } from '$lib/state/bandWatch.svelte'
    import { client } from '$lib/state/client.svelte'
    import type { DeviceStatus } from '$lib/state/status'
    import { Button } from '$lib/ui'
    import { bandName } from './bandText'

    interface Props {
        device: DeviceView
        status: DeviceStatus
    }

    let { device, status }: Props = $props()

    // An active device that this client is not connected to is serving another PC.
    const heldElsewhere = $derived(device.active && !device.connected)

    // Set when another PC took this device over, or this device's session was connected from elsewhere.
    const takenOver = $derived.by(() => {
        const session = client.session
        if (session?.deviceId !== device.deviceId || session.state.kind !== 'takenOver') return null

        return session.state
    })

    // Another device's header has nothing to say about a band change. Asked of the change, not the session, so that an
    // outcome still shows if the session has lost the device by then.
    const band = $derived(bandWatch.change?.device === device.deviceId ? bandWatch.change : null)
</script>

<!-- Lasting states stay inline, whichever tab is open: they say why the other tabs may have nothing to show -->
{#if takenOver}
    <p class="notice" transition:reveal>
        <Info size="1.1em" aria-hidden="true" />
        {takenOver.by !== null ? m.devices_notice_taken_over({ holder: takenOver.by }) : m.devices_notice_replaced()}
    </p>
{:else if heldElsewhere}
    <p class="notice" transition:reveal><Info size="1.1em" aria-hidden="true" />{m.devices_notice_other_pc()}</p>
{:else if device.encryptionRefused}
    <p class="notice" transition:reveal><Info size="1.1em" aria-hidden="true" />{m.devices_notice_plaintext()}</p>
{:else if status.kind === 'reconnecting'}
    <p class="notice" transition:reveal><Info size="1.1em" aria-hidden="true" />{m.devices_notice_reconnecting()}</p>
{:else if status.kind === 'offline'}
    <p class="notice" transition:reveal><Info size="1.1em" aria-hidden="true" />{m.devices_notice_offline()}</p>
{/if}

{#if band !== null}
    <div
        class="notice band"
        class:waiting={band.phase === 'waiting'}
        class:switched={band.phase === 'switched'}
        class:bad={band.phase === 'reverted' || band.phase === 'unknown'}
        role="status"
        transition:reveal
    >
        {#if band.phase === 'waiting'}
            <Wifi size="1.25em" aria-hidden="true" />
        {:else if band.phase === 'switched'}
            <CircleCheck size="1.25em" aria-hidden="true" />
        {:else}
            <TriangleAlert size="1.25em" aria-hidden="true" />
        {/if}

        <p>
            {#if band.phase === 'waiting'}
                {m.config_band_waiting({ band: bandName(band.to) })}
            {:else if band.phase === 'switched'}
                {m.config_band_switched({ band: bandName(band.to) })}
            {:else if band.phase === 'reverted'}
                {m.config_band_reverted({ band: bandName(band.to), previous: bandName(band.from) })}
            {:else}
                {m.config_band_unknown({ band: bandName(band.to) })}
            {/if}
        </p>

        {#if band.phase !== 'waiting'}
            <Button variant="quiet" size="sm" onclick={() => bandWatch.clear()}>{m.config_band_dismiss()}</Button>
        {/if}
    </div>
{/if}

<style>
    .notice {
        display: flex;
        align-items: flex-start;
        gap: var(--s-3);
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-control);
        background: var(--dusk);
        color: var(--ink-dim);
        font-size: var(--fs-sm);

        & :global(svg) {
            flex: none;
            margin-top: 0.15em;
            color: var(--moon);
        }
    }

    /* The one notice in colour: the connection is going away or has just come back, and the user needs to know which */
    .band {
        align-items: center;
        background: color-mix(in oklab, var(--tone) 16%, var(--dusk));
        color: var(--tone);
        font-size: var(--fs-md);
        font-weight: 500;

        & :global(svg) {
            margin-top: 0;
            color: inherit;
        }

        & p {
            flex: 1;
            min-width: 0;
        }

        &.waiting {
            --tone: var(--warn);
        }

        &.switched {
            --tone: var(--ok);
        }

        &.bad {
            --tone: var(--bad);
        }
    }
</style>
