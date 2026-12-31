import { onDeviceEvent, onReconnected } from './config.svelte'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { toError } from '../api/commands'
import { listenClientEvents, listenProfile } from '../api/events'
import { subscribeFrames, unsubscribeFrames } from '../api/frames'
import { app } from './app.svelte'
import { client } from './client.svelte'
import { firstRun } from './firstRun.svelte'
import { pushFrame } from './frames.svelte'
import { profile } from './profile.svelte'
import { releases } from './releases.svelte'
import { settings } from './settings.svelte'

/** The startup steps in the order they run. */
export const STARTUP_STEPS = ['build', 'settings', 'events', 'snapshot', 'network', 'frames'] as const

export type StartupStep = (typeof STARTUP_STEPS)[number]

/** How long a start may take before the splash screen appears. */
const SPLASH_DELAY_MS = 300

/** Show the window; failing is harmless because the backend shows it itself after a few seconds. */
async function showWindow(): Promise<void> {
    try {
        await getCurrentWindow().show()
    } catch (error) {
        console.warn('could not show the window', error)
    }
}

/** Runs the startup sequence and reports how far it got. */
class StartupStore {
    /** Index into {@link STARTUP_STEPS} of the step that is running. */
    stepIndex = $state(0)
    done = $state(false)

    /** Set when the app cannot run; the splash shows it and the pages never render. */
    error = $state<string | null>(null)

    /** A non-fatal problem, such as snapshots that failed to load. */
    warning = $state<string | null>(null)

    /** True once the start has taken longer than the splash delay. */
    slow = $state(false)

    private disposed = false
    private unlisten: (() => void) | undefined
    private subscribed = false

    get step(): StartupStep {
        return STARTUP_STEPS[this.stepIndex]
    }

    /** Share of the steps that are behind us, 0 to 1. */
    get progress(): number {
        return this.done ? 1 : this.stepIndex / STARTUP_STEPS.length
    }

    /** Run the sequence; call once from the root layout. */
    start(): void {
        const slowTimer = setTimeout(() => (this.slow = true), SPLASH_DELAY_MS)

        this.run()
            .catch(error => this.fail(toError(error).message))
            .finally(() => clearTimeout(slowTimer))
    }

    /** Undo what the sequence set up: listener and frame subscription. */
    dispose(): void {
        this.disposed = true
        this.unlisten?.()
        releases.stop()

        // Best effort: the backend also forgets a channel whose webview is gone.
        if (this.subscribed) unsubscribeFrames().catch(() => {})
    }

    private async fail(message: string): Promise<void> {
        this.error = message

        // The user needs a window to read the error in.
        await showWindow()
    }

    private async run(): Promise<void> {
        // Build info first: it is the only command that works when the client did not start.
        const buildError = await app.loadBuildInfo()
        const failure = buildError ?? app.startupError
        if (failure !== null) return this.fail(failure)

        // Settings before the window shows, so the first painted frame already has the user's scale and language.
        this.stepIndex = 1
        this.warning = await settings.load()
        if (this.disposed) return
        await showWindow()

        // Listen before reading snapshots so no event falls into the gap.
        this.stepIndex = 2
        const off = await listenClientEvents(event => {
            const wasConnected = client.session?.state.kind === 'connected'

            client.handle(event)

            if (event.type === 'device') onDeviceEvent(event.data)
            if (event.type !== 'session') return

            const connected = event.data.state.kind === 'connected'

            if (connected && !wasConnected) {
                onReconnected(event.data.deviceId)
                void releases.deviceConnected()
            } else if (!connected && wasConnected) releases.deviceLost()
        })
        const offProfile = await listenProfile(view => profile.adopt(view))
        if (this.disposed) {
            off()
            offProfile()

            return
        }
        this.unlisten = () => {
            off()
            offProfile()
        }

        void profile.load()

        this.stepIndex = 3
        this.warning = (await client.refresh()) ?? this.warning

        this.stepIndex = 4
        this.warning = (await app.loadNetworkInfo()) ?? this.warning

        // The layout may have been torn down while the snapshots loaded.
        if (this.disposed) return

        this.stepIndex = 5
        await subscribeFrames(pushFrame)
        this.subscribed = true

        // Torn down during the subscribe call: dispose() ran before `subscribed` was set, so undo it here.
        if (this.disposed) return void unsubscribeFrames().catch(() => {})

        firstRun.greetIn(navigator.language)
        this.done = true

        // Not a step: the app never waits for the internet
        void releases.start()
    }
}

export const startup = new StartupStore()
