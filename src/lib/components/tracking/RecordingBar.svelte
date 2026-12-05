<script lang="ts">
    import { getRecordingState, startRecording, startReplay, stopRecording, stopReplay } from '$lib/api/commands'
    import type { RecordingState } from '$lib/api/types'
    import { CP } from '$lib/components/settings/params'
    import { m } from '$lib/paraglide/messages'
    import { Action } from '$lib/state/action.svelte'
    import { config } from '$lib/state/config.svelte'
    import { Badge, Button, NumberStepper, Switch } from '$lib/ui'

    interface Props {
        /** Camera names in stream order. */
        titles: string[]
    }

    let { titles }: Props = $props()

    /** How often the status is read while the bar shows. */
    const POLL_MS = 500

    /** The camera settings a recording keeps in its header, by the names the protocol gives them. */
    const SENSOR_PARAMS = [
        'ROI_SCALE',
        'ROI_X',
        'ROI_Y',
        'FLIP_X',
        'FLIP_Y',
        'LED_DUTY',
        'AEC_ENABLE',
        'AEC_TARGET',
        'EXPOSURE_US',
        'GAIN',
        'ACTUAL_EXPOSURE_US',
        'ACTUAL_GAIN',
        'READOUT_MODE',
        'FPS_TARGET'
    ] as const satisfies readonly (keyof typeof CP)[]

    const action = new Action()
    const store = config.capture

    let current = $state.raw<RecordingState | null>(null)
    let cameras = $state([true, true, false])
    let maxSeconds = $state(60)
    let looping = $state(true)

    const recording = $derived(current?.recording ?? null)
    const replay = $derived(current?.replay ?? null)
    const recordingNow = $derived(recording !== null && !recording.done)
    const replayingNow = $derived(replay !== null && !replay.done)

    $effect(() => store.acquire())

    $effect(() => {
        let ended = false

        const poll = async () => {
            try {
                const next = await getRecordingState()
                if (!ended) current = next
            } catch {
                // The next poll tries again; a lasting failure shows as a status that stops moving.
            }
        }

        void poll()
        const timer = setInterval(() => void poll(), POLL_MS)

        return () => {
            ended = true
            clearInterval(timer)
        }
    })

    /** The file's name without its folder. */
    const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path

    const seconds = (ms: number) => (ms / 1000).toFixed(1)
    const megabytes = (bytes: number) => (bytes / 1e6).toFixed(0)

    /** A name from the local time, such as rec-20261203-193015. */
    function nameNow(): string {
        const now = new Date()
        const two = (n: number) => String(n).padStart(2, '0')

        return `rec-${now.getFullYear()}${two(now.getMonth() + 1)}${two(now.getDate())}-${two(now.getHours())}${two(now.getMinutes())}${two(now.getSeconds())}`
    }

    /** The camera settings the app knows now, per recorded camera. */
    function sensorSnapshot(chosen: number[]): Record<string, Record<string, number>> {
        const snapshot: Record<string, Record<string, number>> = {}

        for (const camera of chosen) {
            const values: Record<string, number> = {}

            for (const name of SENSOR_PARAMS) {
                const value = store.value(CP[name], camera)
                if (typeof value === 'number') values[name] = value
            }

            snapshot[String(camera)] = values
        }

        return snapshot
    }

    async function record() {
        const chosen = cameras.flatMap((on, camera) => (on ? [camera] : []))

        const next = await action.runToast(() =>
            startRecording({ name: nameNow(), cameras: chosen, maxSeconds, sensor: sensorSnapshot(chosen) })
        )
        if (next) current = next
    }

    async function run(fn: () => Promise<RecordingState | null>) {
        const next = await action.runToast(fn)
        if (next) current = next
    }
</script>

<section class="bar" aria-label={m.tracking_recording()}>
    <div class="line">
        <h2>{m.tracking_recording()}</h2>

        {#if replayingNow}
            <Badge tone="info">{m.tracking_replay_badge()}</Badge>
        {/if}
    </div>

    <div class="line">
        <div class="cameras" role="group" aria-label={m.tracking_record_cameras()}>
            {#each titles as title, camera (camera)}
                <button
                    type="button"
                    class="chip"
                    aria-pressed={cameras[camera]}
                    disabled={recordingNow}
                    onclick={() => (cameras[camera] = !cameras[camera])}
                >
                    {title}
                </button>
            {/each}
        </div>

        <NumberStepper
            value={maxSeconds}
            min={10}
            max={600}
            step={10}
            suffix="s"
            disabled={recordingNow}
            aria-label={m.tracking_record_max()}
            decreaseLabel={m.tracking_record_max_less()}
            increaseLabel={m.tracking_record_max_more()}
            onCommit={value => (maxSeconds = value)}
        />

        {#if recordingNow}
            <Button variant="secondary" disabled={action.pending} onclick={() => run(stopRecording)}>
                {m.tracking_record_stop()}
            </Button>
        {:else}
            <Button variant="secondary" disabled={action.pending || !cameras.some(Boolean)} onclick={record}>
                {m.tracking_record_start()}
            </Button>
        {/if}

        {#if recording !== null}
            <span class="status num">
                {recording.done
                    ? m.tracking_record_saved({
                          name: fileName(recording.path),
                          elapsed: seconds(recording.elapsedMs),
                          size: megabytes(recording.bytes)
                      })
                    : m.tracking_record_running({
                          elapsed: seconds(recording.elapsedMs),
                          max: seconds(recording.maxMs),
                          size: megabytes(recording.bytes)
                      })}
            </span>
        {/if}
    </div>

    {#if recording?.error}
        <p class="error" role="alert">{recording.error}</p>
    {:else if recording !== null && recording.dropped > 0}
        <p class="warn">{m.tracking_record_dropped({ count: recording.dropped })}</p>
    {/if}

    <div class="line">
        <label class="loop">
            <Switch bind:checked={looping} disabled={replayingNow} />
            {m.tracking_replay_loop()}
        </label>

        {#if replayingNow}
            <Button variant="secondary" disabled={action.pending} onclick={() => run(stopReplay)}>
                {m.tracking_replay_stop()}
            </Button>
        {:else}
            <Button variant="secondary" disabled={action.pending} onclick={() => run(() => startReplay(looping))}>
                {m.tracking_replay_start()}
            </Button>
        {/if}

        {#if replay !== null}
            <span class="status num">
                {replay.done
                    ? m.tracking_replay_ended({ name: fileName(replay.path) })
                    : m.tracking_replay_running({
                          name: fileName(replay.path),
                          position: seconds(replay.positionMs),
                          duration: seconds(replay.durationMs)
                      })}
            </span>
        {/if}
    </div>

    {#if replay?.error}
        <p class="error" role="alert">{replay.error}</p>
    {/if}

    <p class="hint">{m.tracking_replay_hint()}</p>

    {#if current !== null && current.folder !== ''}
        <p class="hint">{m.tracking_record_folder({ folder: current.folder })}</p>
    {/if}
</section>

<style>
    .bar {
        display: grid;
        gap: var(--s-3);
        padding: var(--s-3) var(--s-4);
        border-radius: var(--r-panel);
        background: var(--dusk);
    }

    .line {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--s-3);
    }

    h2 {
        font-family: var(--font-body);
        font-size: var(--fs-md);
        letter-spacing: 0;
    }

    .cameras {
        display: flex;
        gap: var(--s-1);
    }

    /* A camera that is chosen takes the moon tint, as an on toggle does elsewhere */
    .chip {
        padding: var(--s-1) var(--s-3);
        border: 0;
        border-radius: var(--r-pill);
        background: var(--twilight);
        color: var(--ink-dim);
        font-size: var(--fs-sm);
        cursor: pointer;

        &[aria-pressed='true'] {
            background: var(--moon-soft);
            color: var(--moon);
        }

        &:disabled {
            cursor: default;
            opacity: 0.6;
        }

        &:focus-visible {
            outline: 2px solid var(--moon);
            outline-offset: 2px;
        }
    }

    .loop {
        display: inline-flex;
        align-items: center;
        gap: var(--s-2);
        font-size: var(--fs-sm);
    }

    .status,
    .hint {
        margin: 0;
        color: var(--ink-dim);
        font-size: var(--fs-sm);
    }

    .error {
        margin: 0;
        color: var(--bad);
        font-size: var(--fs-sm);
    }

    .warn {
        margin: 0;
        color: var(--warn);
        font-size: var(--fs-sm);
    }
</style>
