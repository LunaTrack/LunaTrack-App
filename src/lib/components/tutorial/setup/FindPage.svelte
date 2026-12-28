<script lang="ts">
    import CircleCheck from '@lucide/svelte/icons/circle-check'
    import RefreshCw from '@lucide/svelte/icons/refresh-cw'
    import { probe } from '$lib/api/commands'
    import type { DeviceView } from '$lib/api/types'
    import { shortId } from '$lib/components/devices/devices'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { deviceStatus, statusLabel } from '$lib/state/status'
    import { Badge, Button } from '$lib/ui'
    import GuideSheet from './GuideSheet.svelte'
    import Tracker from './Tracker.svelte'

    interface Props {
        /** The trackers on the network. */
        found: DeviceView[]
    }

    let { found }: Props = $props()

    const search = new Action()
</script>

<GuideSheet>
    {#snippet figure()}
        <svg viewBox="0 0 320 300">
            <!-- The tracker and this PC meet at the router -->
            <path class="link" class:found={found.length > 0} d="M75 128 C 75 200, 120 214, 150 214" />
            <path class="link" class:found={found.length > 0} d="M242 128 C 242 200, 200 214, 170 214" />

            <g transform="translate(20 38)"><Tracker light="var(--ok)" scale={1.3} /></g>

            <rect class="shape" x="186" y="40" width="112" height="74" rx="8" />
            <rect class="screen" x="194" y="48" width="96" height="58" rx="3" />
            <path class="stand" d="M242 114 V128 M218 128 H266" />

            <path class="stand" d="M124 200 V172 M196 200 V172" />
            <rect class="shape" x="108" y="198" width="104" height="34" rx="8" />
            <circle class="lamp" cx="126" cy="215" r="4" />
            <circle class="lamp" cx="140" cy="215" r="4" />
        </svg>
    {/snippet}

    <!-- The tracker announces itself once a second, so it shows up here without a search -->
    <div class="result" role="status">
        {#if found.length > 0}
            <ul>
                {#each found as device (device.deviceId)}
                    {@const status = deviceStatus(device, client.session)}

                    <li>
                        <CircleCheck size="1.4em" aria-hidden="true" />
                        <span class="name">{device.name}</span>
                        <span class="id num">{shortId(device.deviceId)}</span>
                        <Badge tone={status.tone}>{statusLabel(status.kind)}</Badge>
                    </li>
                {/each}
            </ul>

            <p>{m.setup_find_found_text()}</p>
        {:else}
            <p>{m.setup_find_text()}</p>
        {/if}
    </div>

    {#if found.length === 0}
        <div class="checks">
            <h3>{m.setup_find_missing()}</h3>

            <ul>
                <li>{m.setup_find_amber()}</li>
                <li>{m.setup_find_network()}</li>
                <li>{m.setup_find_firewall()}</li>
            </ul>
        </div>

        <div>
            <Button busy={search.pending} onclick={() => search.run(probe)}>
                {#snippet icon()}<RefreshCw size="1.1em" aria-hidden="true" />{/snippet}
                {m.devices_search_again()}
            </Button>
        </div>

        {#if search.error !== null}
            <p class="error">{search.error}</p>
        {/if}
    {/if}
</GuideSheet>

<style>
    .link {
        fill: none;
        stroke: var(--twilight-hi);
        stroke-width: 4;
        stroke-dasharray: 2 10;
        stroke-linecap: round;

        &.found {
            stroke: var(--ok);
            stroke-dasharray: none;
        }
    }

    .shape {
        fill: var(--twilight);
        stroke: var(--ink-faint);
        stroke-width: 2;
    }

    .screen {
        fill: var(--void);
    }

    .stand {
        fill: none;
        stroke: var(--ink-faint);
        stroke-width: 4;
        stroke-linecap: round;
    }

    .lamp {
        fill: var(--ok);
    }

    .result {
        display: grid;
        gap: var(--s-4);

        & ul {
            display: grid;
            gap: var(--s-2);
            margin: 0;
            padding: 0;
            list-style: none;
        }

        & li {
            display: flex;
            align-items: center;
            gap: var(--s-3);
            padding: var(--s-3) var(--s-4);
            border-radius: var(--r-control);
            background: var(--dusk);
        }

        & li > :global(svg) {
            flex: none;
            color: var(--ok);
        }
    }

    .name {
        overflow: hidden;
        font-weight: 500;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .id {
        flex: 1;
        color: var(--ink-faint);
        font-size: var(--fs-sm);
    }

    .checks {
        display: grid;
        gap: var(--s-2);
        color: var(--ink-dim);

        & h3 {
            color: var(--ink);
            font-family: var(--font-body);
            font-size: var(--fs-md);
            letter-spacing: 0;
        }

        & ul {
            display: grid;
            gap: var(--s-2);
            margin: 0;
            padding-left: var(--s-5);
        }
    }

    .error {
        color: var(--bad);
    }
</style>
