<script lang="ts">
    import Settings from '@lucide/svelte/icons/settings'
    import { goto } from '$app/navigation'
    import { restartCapture, startCapture, stopCapture } from '$lib/api/commands'
    import { m } from '$lib/paraglide/messages'
    import { captureOf } from '$lib/state/config'
    import { Action } from '$lib/state/action.svelte'
    import { client } from '$lib/state/client.svelte'
    import { frameRates } from '$lib/state/frames.svelte'
    import { captureAvailability } from '$lib/state/reducer'
    import { sessionSummary, statusLabel } from '$lib/state/status'
    import { Badge, Button, Panel, Segmented, Switch } from '$lib/ui'
    import CaptureSettingsPopup from './CaptureSettingsPopup.svelte'

    const action = new Action()

    let settingsOpen = $state(false)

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
</script>

<Panel>
    {#snippet heading()}{m.tracking_capture()}{/snippet}
    {#snippet aside()}<Badge tone={summary.tone}>{statusLabel(summary.stateKind)}</Badge>{/snippet}

    {#if epoch !== null}
        <p class="epoch num">{m.tracking_epoch({ epoch })}</p>
    {/if}

    {#if hasDevice}
        <div class="buttons">
            <Button
                variant={available.start ? 'primary' : 'secondary'}
                disabled={!available.start}
                onclick={() => action.run(startCapture)}
            >
                {m.tracking_start()}
            </Button>

            <Button disabled={!available.stop} onclick={() => action.run(stopCapture)}>{m.tracking_stop()}</Button>

            <Button variant="secondary" disabled={!available.restart} onclick={() => action.run(restartCapture)}>
                {m.tracking_restart()}
            </Button>
        </div>

        <div class="settings">
            <Button variant="secondary" disabled={captureOf(client.session) === null} onclick={() => (settingsOpen = true)}>
                {#snippet icon()}<Settings size="1em" aria-hidden="true" />{/snippet}
                {m.config_capture_settings()}
            </Button>
        </div>

        {#if settingsOpen}
            <CaptureSettingsPopup bind:open={settingsOpen} />
        {/if}
    {:else}
        <div class="none">
            <p>{m.tracking_not_connected()}</p>

            <Button variant="quiet" size="sm" onclick={() => goto('/devices')}>{m.tracking_go_to_devices()}</Button>
        </div>
    {/if}

    {#if action.error}
        <p class="error" role="alert">{action.error}</p>
    {/if}

    <section class="later">
        <h3>{m.tracking_later_heading()}</h3>

        <div class="option">
            <p>{m.tracking_frame_rate()}</p>

            <Segmented
                value="30"
                disabled
                aria-label={m.tracking_frame_rate()}
                options={[
                    { value: '15', label: '15' },
                    { value: '30', label: '30' },
                    { value: '60', label: '60' }
                ]}
            />
        </div>

        <div class="option row">
            <p id="pause-label">{m.tracking_pause()}</p>

            <Switch disabled aria-labelledby="pause-label" />
        </div>

        <p class="hint">{m.tracking_needs_device_support()}</p>
    </section>
</Panel>

<style>
    .epoch {
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: var(--s-2);
    }

    /* Apart from the capture buttons: it changes settings, not what capture is doing */
    .settings {
        padding-top: var(--s-2);
    }

    .none {
        display: grid;
        justify-items: start;
        gap: var(--s-2);
        color: var(--ink-dim);
        font-size: var(--fs-sm);

        /* Sits flush with the text above it: it is a link in the sentence, not a button in a row */
        & :global(.lt-button) {
            margin-left: calc(-1 * var(--s-3));
        }
    }

    .error {
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    /* Capped so the switch stays near its label when the panel spans the whole page */
    .later {
        display: grid;
        gap: var(--s-3);
        max-width: 20rem;
        padding-top: var(--s-2);

        & h3 {
            color: var(--ink-dim);
            font-family: var(--font-body);
            font-size: var(--fs-sm);
            font-weight: 500;
            letter-spacing: 0;
        }
    }

    .option {
        display: grid;
        justify-items: start;
        gap: var(--s-2);
        font-size: var(--fs-sm);

        &.row {
            grid-template-columns: 1fr auto;
            align-items: center;
        }
    }

    .hint {
        color: var(--ink-faint);
        font-size: var(--fs-xs);
    }
</style>
