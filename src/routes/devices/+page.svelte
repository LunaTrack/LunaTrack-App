<script lang="ts">
    import Antenna from '@lucide/svelte/icons/antenna'
    import RefreshCw from '@lucide/svelte/icons/refresh-cw'
    import { onMount } from 'svelte'
    import { probe } from '$lib/api/commands'
    import DeviceCard from '$lib/components/devices/DeviceCard.svelte'
    import DeviceDetails from '$lib/components/devices/DeviceDetails.svelte'
    import { resolveSelection } from '$lib/components/devices/devices'
    import Page from '$lib/components/shell/Page.svelte'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { startup } from '$lib/state/startup.svelte'
    import { deviceStatus } from '$lib/state/status'
    import { Button } from '$lib/ui'

    const search = new Action()

    // The user's pick; the default and a vanished pick are resolved below.
    let chosen = $state<string | null>(null)

    // "Last seen" is relative, so it needs a clock; once every 15 s is fine for minutes-level text.
    let now = $state(Date.now())

    const selectedId = $derived(resolveSelection(client.devices, chosen))
    const selected = $derived(client.devices.find(d => d.deviceId === selectedId))

    onMount(() => {
        const timer = setInterval(() => (now = Date.now()), 15_000)

        return () => clearInterval(timer)
    })
</script>

{#snippet searchButton(variant: 'quiet' | 'secondary')}
    <Button {variant} busy={search.pending} onclick={() => search.run(probe)}>
        {#snippet icon()}<RefreshCw size="1.1em" aria-hidden="true" />{/snippet}
        {m.devices_search_again()}
    </Button>
{/snippet}

<Page>
    <!-- Without a selected device the list takes the full width, so the empty state centres in the window -->
    <div class="layout" class:solo={!selected}>
        <div class="list">
            {#if client.devices.length > 0}
                <header>
                    <p class="count">
                        {client.devices.length === 1
                            ? m.devices_count_one()
                            : m.devices_count_many({ count: client.devices.length })}
                    </p>

                    {@render searchButton('quiet')}
                </header>
            {/if}

            {#if search.error}
                <p class="problem" role="alert">{search.error}</p>
            {/if}

            {#if startup.warning}
                <p class="problem">{startup.warning}</p>
            {/if}

            {#if client.devices.length > 0}
                <div class="cards">
                    {#each client.devices as device (device.deviceId)}
                        <DeviceCard
                            {device}
                            status={deviceStatus(device, client.session)}
                            selected={device.deviceId === selectedId}
                            {now}
                            onselect={() => (chosen = device.deviceId)}
                        />
                    {/each}
                </div>
            {:else}
                <div class="empty">
                    <Antenna size="5rem" aria-hidden="true" />

                    <h2>{m.devices_empty_title()}</h2>
                    <p>{m.devices_empty_body()}</p>

                    {@render searchButton('secondary')}
                </div>
            {/if}
        </div>

        {#if selected}
            <div class="side">
                <!-- A new device starts with fresh action state -->
                {#key selected.deviceId}
                    <DeviceDetails device={selected} status={deviceStatus(selected, client.session)} {now} />
                {/key}
            </div>
        {/if}
    </div>
</Page>

<style>
    /* Fills what is left under the header and above the dock; each column scrolls on its own */
    .layout {
        display: grid;
        grid-template-columns: minmax(0, 1fr) 22rem;
        gap: var(--s-6);
        height: calc(100vh - var(--header-h) - var(--page-top) - var(--dock-clearance));

        &.solo {
            grid-template-columns: minmax(0, 1fr);
        }
    }

    .list {
        display: flex;
        flex-direction: column;
        gap: var(--s-4);
        min-height: 0;
    }

    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--s-4);
    }

    .count {
        color: var(--ink-dim);
    }

    .problem {
        color: var(--warn);
        font-size: var(--fs-sm);
    }

    .cards {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(18rem, 1fr));
        align-content: start;
        gap: var(--s-4);
        min-height: 0;
        overflow-y: auto;
    }

    /* Centred in the space the cards would fill */
    .empty {
        flex: 1;
        display: grid;
        align-content: center;
        justify-items: center;
        gap: var(--s-3);
        max-width: 30rem;
        margin-inline: auto;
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

        & :global(.lt-button) {
            margin-top: var(--s-2);
        }
    }

    .side {
        min-height: 0;

        & > :global(.panel) {
            height: 100%;
            overflow-y: auto;
        }
    }
</style>
