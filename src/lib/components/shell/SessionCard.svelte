<script lang="ts">
    import Play from '@lucide/svelte/icons/play'
    import RotateCcw from '@lucide/svelte/icons/rotate-ccw'
    import Square from '@lucide/svelte/icons/square'
    import { page } from '$app/state'
    import { restartCapture, startCapture, stopCapture } from '$lib/api/commands'
    import { reveal } from '$lib/motion'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { place } from '$lib/state/place.svelte'
    import { captureAvailability } from '$lib/state/reducer'
    import { sessionSummary, statusLabel } from '$lib/state/status'
    import { Button, IconButton } from '$lib/ui'

    interface Props {
        /** Show the narrow capsule of the collapsed rail instead of the card. */
        collapsed: boolean
    }

    type Kind = 'start' | 'stop' | 'restart'

    let { collapsed }: Props = $props()

    const action = new Action()

    // Which button's action is running, so only that one shows the spinner
    let running = $state<Kind | null>(null)

    const session = $derived(client.session?.state ?? null)
    const available = $derived(captureAvailability(session))
    const summary = $derived(sessionSummary(client.session, client.devices, client.stats?.streams))

    // A recovering session still has its device, so the controls stay and the state says what is going on
    const hasDevice = $derived(session?.kind === 'connected' || session?.kind === 'recovering')

    // Statistics outlive a connection, so the ping only counts while the device is connected (as on the Devices page)
    const device = $derived(client.devices.find(d => d.deviceId === client.session?.deviceId))
    const ping = $derived(device?.connected ? (client.stats?.control.pingRttMs ?? null) : null)

    const stateText = $derived(statusLabel(summary.stateKind))

    // Only what is known: the frame rate while capture runs, the ping while the device is connected
    const figures = $derived(
        [
            summary.fps === null ? null : m.status_fps({ fps: summary.fps }),
            ping === null ? null : m.devices_detail_ping_value({ ms: ping.toFixed(1) })
        ]
            .filter(figure => figure !== null)
            .join(' · ')
    )

    // The name and state together, for the collapsed dot that has no room for text
    const dotLabel = $derived(
        summary.name === null ? m.status_no_device() : m.session_dot_label({ name: summary.name, state: stateText })
    )

    // The card is about the device in use, so its link leads there, not to one looked at before. On Devices itself the pick
    // stays the user's, since changing it asks about unsaved edits first.
    function lead() {
        if (page.url.pathname !== '/devices') place.device = null
    }

    async function run(kind: Kind, fn: () => Promise<unknown>) {
        if (action.pending) return

        running = kind
        await action.runToast(fn)
        running = null
    }

    /** Whether a button is off: the capture state forbids it, or another button's action is running. */
    const off = (kind: Kind, allowed: boolean) => !allowed || (action.pending && running !== kind)
</script>

{#if collapsed}
    <section class="capsule" aria-label={m.session_label()}>
        <a class="dot-circle {summary.tone}" href="/devices" aria-label={dotLabel} title={dotLabel} onclick={lead}>
            <span class="dot" aria-hidden="true"></span>
        </a>

        {#if hasDevice}
            {#if available.stop}
                <IconButton
                    shape="round"
                    variant="soft"
                    aria-label={m.session_stop()}
                    busy={running === 'stop'}
                    disabled={off('stop', true)}
                    onclick={() => run('stop', stopCapture)}
                >
                    <Square size="14" fill="currentColor" aria-hidden="true" />
                </IconButton>
            {:else}
                <IconButton
                    shape="round"
                    variant="soft"
                    aria-label={m.session_start()}
                    busy={running === 'start'}
                    disabled={off('start', available.start)}
                    onclick={() => run('start', startCapture)}
                >
                    <Play size="14" fill="currentColor" aria-hidden="true" />
                </IconButton>
            {/if}

            <IconButton
                shape="round"
                variant="soft"
                aria-label={m.session_restart()}
                busy={running === 'restart'}
                disabled={off('restart', available.restart)}
                onclick={() => run('restart', restartCapture)}
            >
                <RotateCcw size="14" aria-hidden="true" />
            </IconButton>
        {/if}
    </section>
{:else}
    <section class="card" aria-label={m.session_label()}>
        <a class="link {summary.tone}" href="/devices" onclick={lead}>
            <span class="title">
                <span class="dot" aria-hidden="true"></span>
                <span class="name">{summary.name ?? m.status_no_device()}</span>
            </span>

            {#if summary.name !== null}
                <span class="meta" transition:reveal>
                    <span>{stateText}</span>

                    {#if figures !== ''}
                        <span class="num">{figures}</span>
                    {/if}
                </span>
            {/if}
        </a>

        {#if hasDevice}
            <div class="buttons" transition:reveal>
                {#if available.stop}
                    <Button
                        size="sm"
                        busy={running === 'stop'}
                        disabled={off('stop', true)}
                        onclick={() => run('stop', stopCapture)}
                    >
                        {m.tracking_stop()}
                    </Button>
                {:else}
                    <Button
                        size="sm"
                        variant="primary"
                        busy={running === 'start'}
                        disabled={off('start', available.start)}
                        onclick={() => run('start', startCapture)}
                    >
                        {m.tracking_start()}
                    </Button>
                {/if}

                <Button
                    size="sm"
                    busy={running === 'restart'}
                    disabled={off('restart', available.restart)}
                    onclick={() => run('restart', restartCapture)}
                >
                    {m.tracking_restart()}
                </Button>
            </div>
        {/if}
    </section>
{/if}

<style>
    /* The tone classes colour the dot */
    .link,
    .dot-circle {
        --tone: var(--ink-faint);

        &.ok {
            --tone: var(--ok);
        }

        &.warn {
            --tone: var(--warn);
        }

        &.bad {
            --tone: var(--bad);
        }

        &.info {
            --tone: var(--info);
        }

        &.moon {
            --tone: var(--moon);
        }
    }

    .dot {
        flex: none;
        width: 8px;
        height: 8px;
        border-radius: 50%;
        background: var(--tone);
        transition: background-color var(--t-mid) var(--ease);
    }

    .card {
        display: flex;
        flex-direction: column;
        gap: var(--s-2);
        padding: var(--s-3);
        border-radius: var(--r-panel);
        background: var(--dusk);
    }

    .link {
        display: flex;
        flex-direction: column;
        gap: var(--s-1);
        min-width: 0;
        color: inherit;
        text-decoration: none;
    }

    .title {
        display: flex;
        align-items: center;
        gap: var(--s-2);
        min-width: 0;
    }

    .name {
        min-width: 0;
        overflow: hidden;
        font-weight: 500;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .meta {
        display: grid;
        color: var(--ink-dim);
        font-size: var(--fs-xs);
    }

    /* The rail's width and the font scale are the user's, so the buttons stack when they no longer fit side by side */
    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);

        & :global(.lt-button) {
            flex: 1 1 auto;
            min-height: 36px;
        }
    }

    .capsule {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: var(--s-2);
        padding: var(--s-1);
        border-radius: var(--r-pill);
        background: var(--dusk);
    }

    /* The circle has the size of the buttons, so the dot's margins match theirs */
    .dot-circle {
        display: grid;
        place-items: center;
        width: 36px;
        height: 36px;
        border-radius: 50%;
        background: transparent;
        transition: background-color var(--t-quick) var(--ease);

        &:hover {
            background: var(--twilight);
        }

        & .dot {
            width: 10px;
            height: 10px;
        }
    }
</style>
