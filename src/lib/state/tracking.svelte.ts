import {
    downloadLeapModel,
    getTrackingState,
    getTrackingStats,
    importModel,
    isNoReleaseError,
    isUnreachableError,
    removeModel,
    selectCheekModel,
    selectModel,
    setOutputSettings,
    setSlotOptions,
    setTrackingPaused,
    toError
} from '../api/commands'
import type { ModelKind, OutputSettings, Processor, TrackingSlot, TrackingState, TrackingStats } from '../api/types'
import { m } from '$lib/paraglide/messages'
import { calibration } from './calibration.svelte'
import { slotOfKind } from './tracking'
import { toasts } from './toast.svelte'

/** How often the state and the statistics are read while someone watches. */
export const POLL_MS = 1000

/** The group an action error shows in: a tracker slot, or the output group. */
export type ErrorGroup = TrackingSlot | 'output'

/**
 * The toast for a calibration swap of a slot.
 *
 * @param slot The slot that was swapped; eye when the backend names none.
 * @param restored Whether the saved calibration came back.
 */
function swapMessage(slot: TrackingSlot | null, restored: boolean): string {
    if (slot === 'face') return restored ? m.track_face_swap_saved() : m.track_face_swap_defaults()

    return restored ? m.track_eye_swap_saved() : m.track_eye_swap_defaults()
}

/** What the user reads when the LunaTrack-LEAP download failed. */
function downloadError(message: string): string {
    if (isNoReleaseError(message)) return m.track_leap_no_release()
    if (isUnreachableError(message)) return m.track_leap_unreachable()

    return m.track_leap_failed({ error: message })
}

/** Tracking settings, mirrored from the backend. Call {@link TrackingStore.watch} while a page showing it lives. */
export class TrackingStore {
    /** The tracking state, or null until the first read. */
    state = $state.raw<TrackingState | null>(null)

    /** Timing figures, or null until the first read. */
    stats = $state.raw<TrackingStats | null>(null)

    /** The message of the last failure, or null. */
    error = $state<string | null>(null)

    /** The group the failure belongs to, so only that group shows it; null for a poll failure or a whole-page one. */
    errorSlot = $state<ErrorGroup | null>(null)

    /** LunaTrack-LEAP is being downloaded. */
    downloading = $state(false)

    // Plain fields: nothing renders from these.
    #watchers = 0
    #timer: ReturnType<typeof setInterval> | null = null
    #pollFailed = false
    #polling = false

    // Counts the states that actions brought, to tell whether a poll began before the newest one
    #actionStates = 0

    // The swap count of the last state; null until the first one, so the first read announces nothing
    #swapCount: number | null = null

    /**
     * Start the poll, or join the one running. The poll stops when the last watcher stops.
     *
     * @returns A function that ends this watcher; calling it again does nothing.
     */
    watch(): () => void {
        this.#watchers += 1

        if (this.#watchers === 1) {
            void this.#poll()
            this.#timer = setInterval(() => void this.#poll(), POLL_MS)
        }

        let active = true

        return () => {
            if (!active) return
            active = false

            this.#watchers -= 1

            if (this.#watchers === 0 && this.#timer !== null) {
                clearInterval(this.#timer)
                this.#timer = null
            }
        }
    }

    /** Read the state once, for what needs it before any page that shows it. */
    refresh(): Promise<void> {
        return this.#poll()
    }

    /**
     * Read the state and the statistics once, unless a read is still under way. A failure shows as the store's error,
     * until a read works again.
     */
    async #poll(): Promise<void> {
        if (this.#polling) return
        this.#polling = true

        const actionStates = this.#actionStates

        try {
            const [state, stats] = await Promise.all([getTrackingState(), getTrackingStats()])

            // An action finished meanwhile, and this read may be from before it; the next poll catches up
            if (actionStates === this.#actionStates) this.#setState(state)
            this.stats = stats

            // Only a failure of the poll itself is cleared here; an action's error stays until the next action
            if (this.#pollFailed) {
                this.error = null
                this.#pollFailed = false
            }
        } catch (reason) {
            this.error = toError(reason).message
            this.errorSlot = null
            this.#pollFailed = true
        } finally {
            this.#polling = false
        }
    }

    /**
     * Keep a new state. A swap of the calibration that is new since the last state reloads the calibration and
     * tells the user; the first state only sets the count, so an old swap is not announced again.
     *
     * @param next The state the backend just gave.
     */
    #setState(next: TrackingState): void {
        const { count, slot, restored } = next.calibrationSwap
        const previous = this.#swapCount

        this.state = next

        // The count only grows; an older one is from before a swap that was already announced
        if (previous !== null && count <= previous) return
        this.#swapCount = count

        if (previous === null) return

        void calibration.reload()
        toasts.info(swapMessage(slot, restored))
    }

    /**
     * Keep the state an action brought, over any poll that began before it.
     *
     * @param next The state the action's command gave.
     */
    #keepAction(next: TrackingState): void {
        this.#actionStates += 1
        this.#setState(next)
    }

    /**
     * Run an action and keep its result. A failure becomes the error, shown by the slot it belongs to.
     *
     * @param slot The group the action is about, or null when it is not about one.
     * @param action The command; it resolves with the new state, or null when nothing changed.
     */
    async #run(slot: ErrorGroup | null, action: () => Promise<TrackingState | null>): Promise<void> {
        try {
            const next = await action()

            // A cancelled dialog changes nothing, not even the error
            if (next === null) return

            this.#keepAction(next)
            this.error = null
            this.errorSlot = null
            this.#pollFailed = false
        } catch (reason) {
            this.error = toError(reason).message
            this.errorSlot = slot
        }
    }

    /**
     * Import a model file of a kind. Does nothing when the user cancels the file dialog.
     *
     * @param kind The kind of model.
     */
    importModel(kind: ModelKind): Promise<void> {
        return this.#run(slotOfKind(kind), () => importModel(kind))
    }

    /**
     * Download the newest LunaTrack-LEAP and use it as the eye model. Does nothing while a download is under way.
     *
     * How it ended shows as a toast: it can take a while, and it also starts from places without a group for the error.
     */
    async downloadLeap(): Promise<void> {
        if (this.downloading) return
        this.downloading = true

        try {
            const next = await downloadLeapModel()

            this.#keepAction(next)
            this.error = null
            this.errorSlot = null
            this.#pollFailed = false

            toasts.info(m.track_leap_done())
        } catch (reason) {
            toasts.error(downloadError(toError(reason).message))
        } finally {
            this.downloading = false
        }
    }

    /**
     * Remove an imported model.
     *
     * @param id The model's id.
     */
    removeModel(id: string): Promise<void> {
        const kind = this.state?.models.find(model => model.id === id)?.kind

        return this.#run(kind ? slotOfKind(kind) : null, () => removeModel(id))
    }

    /**
     * Choose the model of a slot.
     *
     * @param slot The tracker slot.
     * @param id The model's id, or null for none.
     */
    selectModel(slot: TrackingSlot, id: string | null): Promise<void> {
        return this.#run(slot, () => selectModel(slot, id))
    }

    /**
     * Choose the second face model that reads puffs of one cheek.
     *
     * @param id The model's id, or null for none.
     */
    selectCheekModel(id: string | null): Promise<void> {
        return this.#run('face', () => selectCheekModel(id))
    }

    /**
     * Set how a slot's model is processed.
     *
     * @param slot The tracker slot.
     * @param processor The processor the user asked for.
     * @param cpuThreads Threads for the CPU, 1 to 8.
     */
    setSlotOptions(slot: TrackingSlot, processor: Processor, cpuThreads: number): Promise<void> {
        return this.#run(slot, () => setSlotOptions(slot, processor, cpuThreads))
    }

    /**
     * Pause the models, or run them again. Rejects on a failure, because the button is on the Tracking page, which
     * shows no group for the store's error.
     *
     * @param paused Whether the models should rest.
     */
    async setPaused(paused: boolean): Promise<void> {
        this.#keepAction(await setTrackingPaused(paused))
    }

    /**
     * Set where the tracking values are sent. A rejected value shows in the output group.
     *
     * @param output The new output settings.
     */
    setOutput(output: OutputSettings): Promise<void> {
        return this.#run('output', () => setOutputSettings(output))
    }
}

export const tracking = new TrackingStore()
