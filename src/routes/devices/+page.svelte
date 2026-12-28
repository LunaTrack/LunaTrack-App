<script lang="ts">
    import { page } from '$app/state'
    import Antenna from '@lucide/svelte/icons/antenna'
    import RefreshCw from '@lucide/svelte/icons/refresh-cw'
    import { onMount, untrack } from 'svelte'
    import { flip } from 'svelte/animate'
    import { fade } from 'svelte/transition'
    import { probe } from '$lib/api/commands'
    import DeviceCard from '$lib/components/devices/DeviceCard.svelte'
    import DeviceDetails from '$lib/components/devices/DeviceDetails.svelte'
    import { DeviceForm } from '$lib/components/devices/deviceForm'
    import { DeviceInfo } from '$lib/components/devices/deviceInfo.svelte'
    import { isFormTab, resolveSelection } from '$lib/components/devices/devices'
    import UnsavedDialog from '$lib/components/settings/UnsavedDialog.svelte'
    import { MID_MS, motionMs } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureOf } from '$lib/state/config'
    import { encryption } from '$lib/state/encryption.svelte'
    import { place } from '$lib/state/place.svelte'
    import { startup } from '$lib/state/startup.svelte'
    import { deviceStatus } from '$lib/state/status'
    import { tutorial } from '$lib/state/tutorial.svelte'
    import { update } from '$lib/state/update.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Button, SplitPane } from '$lib/ui'

    /** How long a search shows as running, in ms. The call only sends the question; the answers take about this long. */
    const SEARCH_MS = 1200

    const search = new Action()

    // Everything below that a tab's content would lose when the tab changes lives here, in what stays mounted:
    // the form with its unsaved edits, and the device information.
    const form = new DeviceForm()
    const info = new DeviceInfo()

    // Another page's link may ask for a form tab, such as the one that turns on what it needs. It means the device in use.
    const asked = page.url.searchParams.get('tab')

    if (asked !== null && isFormTab(asked)) {
        place.device = null
        place.deviceTab = asked
    }

    let guard = $state<UnsavedDialog>()

    // The two form tabs share one draft and its Apply bar, so only leaving both takes the edits out of view
    function chooseTab(next: string) {
        if (isFormTab(place.deviceTab) && isFormTab(next)) place.deviceTab = next
        else guard?.leave(() => (place.deviceTab = next))
    }

    function chooseDevice(next: string) {
        if (next !== selectedId) guard?.leave(() => (place.device = next))
    }

    async function searchAgain() {
        await probe()
        await new Promise(resolve => setTimeout(resolve, SEARCH_MS))
    }

    // "Last seen" is relative, so it needs a clock; once every 15 s is fine for minutes-level text.
    let now = $state(Date.now())

    // A pick that has vanished gives way to the default
    const selectedId = $derived(resolveSelection(client.devices, place.device))
    const selected = $derived(client.devices.find(d => d.deviceId === selectedId))

    const sessionDevice = $derived(client.session?.deviceId ?? null)
    const connected = $derived(captureOf(client.session) !== null)

    // The device an update began on: the session may lose its device while that one restarts.
    let updateDevice = $state<string | null>(null)

    onMount(() => {
        const timer = setInterval(() => (now = Date.now()), 15_000)

        return () => clearInterval(timer)
    })

    // The edits and what was read belong to one device, so another one starts clean. Untracked: only a new device counts.
    let formDevice: string | null = null

    $effect(() => {
        const next = sessionDevice

        untrack(() => {
            if (next === null) return

            if (formDevice !== null && formDevice !== next) {
                form.draft.discard()
                info.reset()
            }

            formDevice = next
        })
    })

    $effect(() => {
        const phase = update.phase
        const device = sessionDevice

        untrack(() => {
            if (phase === null) updateDevice = null
            else if (updateDevice === null) updateDevice = device
        })
    })

    // Each connection ends what the last policy change had to say. Untracked: its result arrives while connected.
    $effect(() => {
        void sessionDevice

        if (connected) untrack(() => encryption.clear())
    })

    // Connecting while this page is open must load the values too.
    $effect(() => {
        if (connected) return form.store.acquire()
    })

    // Each connection may be to another device or another image, and so is each new update phase.
    const phaseKind = $derived(update.phase?.kind)

    $effect(() => {
        void phaseKind
        void sessionDevice

        // Untracked: what the load itself changes must not start the next one.
        if (connected) untrack(() => void info.refresh())
    })
</script>

<UnsavedDialog
    bind:this={guard}
    draft={form.draft}
    apply={form.apply}
    applyLabel={m.config_save_settings()}
    warning={form.applyConfirm === null ? null : m.unsaved_band_warning()}
/>

<SplitPane id="devices.list" defaultSize={280} min={260} max={420} label={m.devices_list_resize()}>
    {#snippet pane()}
        <div class="list" {@attach tourTarget('deviceList')}>
            {#if startup.warning}
                <p class="problem">{startup.warning}</p>
            {/if}

            <div class="cards">
                {#each client.devices as device (device.deviceId)}
                    <div animate:flip={{ duration: motionMs(MID_MS) }} transition:fade={{ duration: motionMs(MID_MS) }}>
                        <DeviceCard
                            {device}
                            status={deviceStatus(device, client.session)}
                            selected={device.deviceId === selectedId}
                            {now}
                            onselect={() => chooseDevice(device.deviceId)}
                        />
                    </div>
                {/each}
            </div>

            <div class="search" {@attach tourTarget('deviceSearch')}>
                <Button busy={search.pending} onclick={() => search.runToast(searchAgain)}>
                    {#snippet icon()}<RefreshCw size="1.1em" aria-hidden="true" />{/snippet}
                    {m.devices_search_again()}
                </Button>
            </div>
        </div>
    {/snippet}

    {#if selected}
        <!-- A new device starts with fresh action state -->
        {#key selected.deviceId}
            <DeviceDetails
                device={selected}
                status={deviceStatus(selected, client.session)}
                {now}
                {form}
                {info}
                {updateDevice}
                bind:tab={() => place.deviceTab, chooseTab}
            />
        {/key}
    {:else}
        <div class="empty arrive">
            <Antenna size="5rem" aria-hidden="true" />

            <h2>{m.devices_empty_title()}</h2>
            <p>{m.devices_empty_body()}</p>

            <Button onclick={() => tutorial.openSetup()} {@attach tourTarget('deviceSetup')}>{m.devices_empty_setup()}</Button>
        </div>
    {/if}
</SplitPane>

<style>
    /* The cards scroll on their own; Search again stays at the bottom */
    .list {
        display: flex;
        flex-direction: column;
        gap: var(--s-2);
        height: 100%;
        padding: var(--s-3);
        background: var(--dusk);
    }

    .problem {
        color: var(--warn);
        font-size: var(--fs-sm);
    }

    .cards {
        display: grid;
        flex: 1;
        align-content: start;
        gap: var(--s-2);
        min-height: 0;
        overflow-y: auto;
    }

    .search {
        display: grid;

        & > :global(.lt-button) {
            width: 100%;
        }
    }

    /* Centred in the space the detail would fill */
    .empty {
        display: grid;
        align-content: center;
        justify-items: center;
        gap: var(--s-3);
        height: 100%;
        max-width: 30rem;
        margin-inline: auto;
        padding: var(--s-6);
        text-align: center;

        & :global(svg) {
            color: var(--moon);
        }

        & h2 {
            font-size: var(--fs-xl);
        }

        & p {
            color: var(--ink-dim);
        }
    }
</style>
