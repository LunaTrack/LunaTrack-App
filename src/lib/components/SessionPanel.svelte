<script lang="ts">
    import { getStatus, restartCapture, startCapture, stopCapture } from '$lib/api/commands'
    import type { SessionState } from '$lib/api/types'
    import { Action } from '$lib/state/action.svelte'
    import { app } from '$lib/state/app.svelte'
    import { client } from '$lib/state/client.svelte'
    import { captureAvailability } from '$lib/state/reducer'

    const action = new Action()

    let statusHex = $state<string | null>(null)

    const session = $derived(client.session)
    const available = $derived(captureAvailability(session?.state ?? null))

    function describe(state: SessionState): string {
        switch (state.kind) {
            case 'connected':
                return `connected (capture ${state.capture}, epoch ${state.epoch ?? '-'})`
            case 'recovering':
                return `recovering (${state.reason})`
            default:
                return state.kind
        }
    }

    async function onStatus() {
        const hex = await action.run(getStatus)
        if (hex !== undefined) statusHex = hex
    }
</script>

<section>
    <h2>Session</h2>

    {#if session}
        <p>State: <strong>{describe(session.state)}</strong></p>
        <p>
            Device: {session.deviceName ?? '-'}
            {#if session.deviceId}(<code>{session.deviceId}</code>){/if}
        </p>
    {:else}
        <p>No session data yet.</p>
    {/if}

    <p>
        <button type="button" disabled={action.pending || !available.start} onclick={() => action.run(startCapture)}>Start</button
        >
        <button type="button" disabled={action.pending || !available.stop} onclick={() => action.run(stopCapture)}>Stop</button>
        <button type="button" disabled={action.pending || !available.restart} onclick={() => action.run(restartCapture)}>
            Restart
        </button>
        <button type="button" disabled={action.pending || !available.status} onclick={onStatus}>Get status</button>
        {#if action.pending}<span>Working...</span>{/if}
    </p>

    {#if action.error}
        <p role="alert">Error: {action.error}</p>
    {/if}

    {#if statusHex !== null}
        <p>Status: <code>{statusHex === '' ? '(empty)' : statusHex}</code></p>
    {/if}

    <h3>Network</h3>
    {#if app.networkInfo}
        <dl>
            <dt>Discovery</dt>
            <dd>{app.networkInfo.discoveryAddr}</dd>
            <dt>Control</dt>
            <dd>{app.networkInfo.controlAddr}</dd>
            <dt>Data port</dt>
            <dd>{app.networkInfo.dataPort}</dd>
        </dl>
    {:else}
        <p>Not available.</p>
    {/if}
</section>
