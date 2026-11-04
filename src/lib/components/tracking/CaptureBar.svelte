<script lang="ts">
    import { goto } from '$app/navigation'
    import { restartCapture, startCapture, stopCapture } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { frameRates } from '$lib/state/frames.svelte'
    import { captureAvailability } from '$lib/state/reducer'
    import { settings } from '$lib/state/settings.svelte'
    import { sessionSummary, statusLabel } from '$lib/state/status'
    import { Badge, Button } from '$lib/ui'

    type Kind = 'start' | 'stop' | 'restart'

    const action = new Action()

    // Which button's action is running, so only that one shows the spinner
    let running = $state<Kind | null>(null)

    const session = $derived(client.session?.state ?? null)
    const available = $derived(captureAvailability(session))
    const summary = $derived(
        sessionSummary(
            client.session,
            client.devices,
            frameRates.fps,
            client.stats?.streams.map(s => s.excluded)
        )
    )

    // A recovering session still has its device, so the controls stay and the status says what is going on.
    const hasDevice = $derived(session?.kind === 'connected' || session?.kind === 'recovering')
    const epoch = $derived(session?.kind === 'connected' ? session.epoch : null)

    async function run(kind: Kind, fn: () => Promise<unknown>) {
        if (action.pending) return

        running = kind
        await action.runToast(fn)
        running = null
    }

    /** Whether a button is off: the capture state forbids it, or another button's action is running. */
    const off = (kind: Kind, allowed: boolean) => !allowed || (action.pending && running !== kind)
</script>

<section class="bar" aria-label={m.tracking_capture()}>
    <h2>{m.tracking_capture()}</h2>

    <Badge tone={summary.tone}>{statusLabel(summary.stateKind)}</Badge>

    {#if epoch !== null && settings.value.developerMode}
        <span class="epoch num">{m.tracking_epoch({ epoch })}</span>
    {/if}

    <div class="spacer"></div>

    {#if hasDevice}
        <Button
            variant={available.start ? 'primary' : 'secondary'}
            busy={running === 'start'}
            disabled={off('start', available.start)}
            onclick={() => run('start', startCapture)}
        >
            {m.tracking_start()}
        </Button>

        <Button busy={running === 'stop'} disabled={off('stop', available.stop)} onclick={() => run('stop', stopCapture)}>
            {m.tracking_stop()}
        </Button>

        <Button
            variant="secondary"
            busy={running === 'restart'}
            disabled={off('restart', available.restart)}
            onclick={() => run('restart', restartCapture)}
        >
            {m.tracking_restart()}
        </Button>
    {:else}
        <p class="none">{m.tracking_not_connected()}</p>

        <Button size="sm" onclick={() => goto('/devices')}>{m.tracking_go_to_devices()}</Button>
    {/if}

    <!-- Later: the button is here so its place is settled, but there is nothing behind it yet -->
    <Button variant="quiet" disabled title={m.tracking_later_heading()}>{m.tracking_pause()}</Button>
</section>

<style>
    .bar {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-3);
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-panel);
        background: var(--dusk);
    }

    h2 {
        font-family: var(--font-body);
        font-size: var(--fs-md);
        letter-spacing: 0;
    }

    .epoch {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    /* Pushes the buttons to the end of the line, and wraps them below the state when the bar is narrow */
    .spacer {
        flex: 1;
    }

    .none {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }
</style>
