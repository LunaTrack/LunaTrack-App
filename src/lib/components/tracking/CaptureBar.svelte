<script lang="ts">
    import { onMount } from 'svelte'
    import { goto } from '$app/navigation'
    import { restartCapture, startCapture, stopCapture } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureAvailability } from '$lib/state/reducer'
    import { settings } from '$lib/state/settings.svelte'
    import { sessionSummary, statusLabel } from '$lib/state/status'
    import { tracking } from '$lib/state/tracking.svelte'
    import { tourTarget } from '$lib/tutorial/targets'
    import { Badge, Button } from '$lib/ui'

    type Kind = 'start' | 'stop' | 'restart'

    const action = new Action()

    // Apart from the capture actions, because pausing the models has nothing to do with capture
    const pausing = new Action()

    // Which button's action is running, so only that one shows the spinner
    let running = $state<Kind | null>(null)

    const session = $derived(client.session?.state ?? null)
    const available = $derived(captureAvailability(session))
    const summary = $derived(sessionSummary(client.session, client.devices, client.stats?.streams))

    // A recovering session still has its device, so the controls stay and the status says what is going on.
    const hasDevice = $derived(session?.kind === 'connected' || session?.kind === 'recovering')
    const epoch = $derived(session?.kind === 'connected' ? session.epoch : null)

    // Without a model there is nothing to pause; the state is null until the first read
    const hasModel = $derived(Boolean(tracking.state?.eye.modelId || tracking.state?.face.modelId))
    const paused = $derived(tracking.state?.paused ?? false)

    // The pause button needs the tracking state while the bar is on screen
    onMount(() => tracking.watch())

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
            {@attach tourTarget('captureStart')}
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

    <!-- Both labels share one place, so the buttons beside it stay where they are when it changes -->
    <Button
        variant={paused ? 'secondary' : 'quiet'}
        busy={pausing.pending}
        disabled={!paused && !hasModel}
        title={!paused && tracking.state && !hasModel ? m.tracking_pause_no_model() : undefined}
        onclick={() => pausing.runToast(() => tracking.setPaused(!paused))}
    >
        <span class="labels">
            <span class:hidden={paused}>{m.tracking_pause()}</span>
            <span class:hidden={!paused}>{m.tracking_resume()}</span>
        </span>
    </Button>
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

    .labels {
        display: grid;

        & > span {
            grid-area: 1 / 1;
            transition:
                opacity var(--t-mid) var(--ease),
                visibility var(--t-mid);
        }
    }

    .hidden {
        visibility: hidden;
        opacity: 0;
    }

    .none {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }
</style>
