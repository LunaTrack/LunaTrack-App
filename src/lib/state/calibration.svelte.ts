import {
    cancelCalibrationJob,
    confirmCalibrationStep,
    curvePresets,
    editCalibration,
    filterParamSpecs,
    getCalibration,
    getCalibrationLayout,
    startCalibrationJob,
    toError,
    undoCalibrationJob,
    unwatchCalibration,
    watchCalibration
} from '../api/commands'
import type {
    AxisParams,
    Calibration,
    CalibrationEdit,
    Domain,
    FilterParamSpecs,
    FilterSettings,
    Item,
    ItemCalib,
    JobKind,
    JobResultView,
    JobStatus,
    Layout,
    LiveSnapshot,
    Preset
} from '../api/types'
import { applyEdit, axisParamsOf, effectiveFilter, findItem, unavailableSet } from './calibration'
import { PreviewQueue, targetKey } from './preview'

/** A preview waiting for the next animation frame. */
interface PendingPreview {
    edit: CalibrationEdit
    onError?: (message: string) => void
}

/** Calibration data and live values, mirrored from the backend. Load it lazily with {@link CalibrationStore.load}. */
class CalibrationStore {
    /** The layout, or null until loaded. */
    layout = $state.raw<Layout | null>(null)

    /** Why the layout override was ignored, if it was. */
    warning = $state.raw<string | null>(null)

    /** `${item}:${actionKey}` of every action the engine cannot run. */
    unavailable = $state.raw<ReadonlySet<string>>(new Set())

    /** The calibration (optimistically updated while an edit is in flight), or null until loaded. */
    calibration = $state.raw<Calibration | null>(null)

    /** Filter parameter descriptions, or null until loaded. */
    specs = $state.raw<FilterParamSpecs | null>(null)

    /** Preset curves by domain, filled by {@link CalibrationStore.loadPresets}. */
    presets = $state.raw<Partial<Record<Domain, Preset[]>>>({})

    /** All of layout, calibration and specs have been loaded. */
    loaded = $state(false)

    /** The last load error, or null. */
    error = $state<string | null>(null)

    /** The newest snapshot, published at most once per animation frame; null when nothing is watched. */
    live = $state.raw<LiveSnapshot | null>(null)

    /** The running job (of any item), from the live snapshot. */
    job = $derived<JobStatus | null>(this.live?.job ?? null)

    /** The job that just ended on the watched item, from the live snapshot. */
    jobResult = $derived<JobResultView | null>(this.live?.jobResult ?? null)

    // Plain fields: none of these should trigger rendering.
    #loading: Promise<string | null> | null = null
    #confirmed: Calibration | null = null
    #inFlight = 0
    #latest: LiveSnapshot | null = null
    #frame = 0
    #stop: (() => Promise<void>) | null = null
    #watchSeq = 0
    #watching = 0
    #resultSeen = false
    #previews = new PreviewQueue<PendingPreview>()
    #previewFrame = 0
    #previewRun: Promise<void> | null = null

    /**
     * Load layout, calibration and filter specs in parallel. Safe to call from several places:
     * a loaded store answers at once and a load in progress is shared.
     *
     * @returns An error message if loading failed (a later call retries), otherwise null.
     */
    load(): Promise<string | null> {
        if (this.loaded) return Promise.resolve(null)

        this.#loading ??= this.#fetchAll().finally(() => (this.#loading = null))

        return this.#loading
    }

    async #fetchAll(): Promise<string | null> {
        try {
            const [info, calibration, specs] = await Promise.all([getCalibrationLayout(), getCalibration(), filterParamSpecs()])

            this.layout = info.layout
            this.warning = info.warning
            this.unavailable = unavailableSet(info.unavailableActions)
            this.#confirmed = calibration
            this.calibration = calibration
            this.specs = specs
            this.error = null
            this.loaded = true

            return null
        } catch (error) {
            this.error = toError(error).message

            return this.error
        }
    }

    /**
     * Load the preset curves of a domain once.
     *
     * @param domain Value range of the axis.
     * @returns The presets; empty if the call failed.
     */
    async loadPresets(domain: Domain): Promise<Preset[]> {
        const cached = this.presets[domain]
        if (cached) return cached

        try {
            const list = await curvePresets(domain)
            this.presets = { ...this.presets, [domain]: list }

            return list
        } catch {
            return []
        }
    }

    /**
     * Apply one edit: shown at once, then replaced by the normalized answer of the backend.
     * Edits may overlap (a dragged slider); the answer of the newest one wins.
     *
     * @param edit The change.
     * @returns An error message if the backend refused; the last confirmed calibration is restored.
     */
    async edit(edit: CalibrationEdit): Promise<string | null> {
        if (this.calibration) this.calibration = applyEdit(this.calibration, edit, this.layout)

        // The final value replaces any preview of the same target that was not sent yet.
        this.#previews.cancel(targetKey(edit))

        this.#inFlight += 1

        try {
            // A preview already on its way must land first, or it could overwrite this edit on the backend.
            await this.#previewRun

            const answer = await editCalibration(edit)

            this.#confirmed = answer
            // An older answer would undo a newer optimistic edit, so only the last one is shown.
            if (this.#inFlight === 1) this.calibration = answer

            return null
        } catch (error) {
            this.calibration = this.#confirmed

            return toError(error).message
        } finally {
            this.#inFlight -= 1
        }
    }

    /**
     * Show an edit at once and send it without saving, at most once per animation frame, for the frames of a drag.
     * Only the newest preview of a target is sent; the answers are not shown, because the final {@link CalibrationStore.edit}
     * of the drag answers with the normalized calibration. Call `edit` when the drag ends.
     *
     * @param edit The change.
     * @param onError Called with the message when the backend refused; the last confirmed calibration is restored.
     */
    preview(edit: CalibrationEdit, onError?: (message: string) => void): void {
        if (this.calibration) this.calibration = applyEdit(this.calibration, edit, this.layout)

        this.#previews.push(targetKey(edit), { edit, onError })

        if (this.#previewFrame) return

        this.#previewFrame = requestAnimationFrame(() => this.#flushPreviews())
    }

    /** Send what is waiting; one batch at a time keeps the backend seeing the previews in order. */
    #flushPreviews(): void {
        this.#previewFrame = 0
        if (this.#previewRun || this.#previews.size === 0) return

        const batch = this.#previews.drain()

        this.#previewRun = (async () => {
            for (const { edit, onError } of batch) {
                try {
                    await editCalibration(edit, false)
                } catch (error) {
                    this.calibration = this.#confirmed
                    onError?.(toError(error).message)
                }
            }
        })().finally(() => {
            this.#previewRun = null

            // Something arrived while the batch was in flight.
            if (this.#previews.size > 0 && !this.#previewFrame) {
                this.#previewFrame = requestAnimationFrame(() => this.#flushPreviews())
            }
        })
    }

    /**
     * Find an item of the layout.
     *
     * @param id Item id.
     */
    item(id: string): Item | undefined {
        return findItem(this.layout, id)
    }

    /**
     * The calibration of one item.
     *
     * @param id Item id.
     */
    itemCalib(id: string): ItemCalib | undefined {
        return this.calibration?.items[id]
    }

    /**
     * The calibration of one axis of one side.
     *
     * @param item Item id.
     * @param side Side id.
     * @param axis Axis id.
     */
    axisParams(item: string, side: string, axis: string): AxisParams | undefined {
        return axisParamsOf(this.calibration, item, side, axis)
    }

    /**
     * The filter an axis really runs (inherit resolved to the global default).
     *
     * @param params The axis calibration.
     */
    effectiveFilter(params: AxisParams): FilterSettings | undefined {
        return this.calibration ? effectiveFilter(params, this.calibration.global) : undefined
    }

    /**
     * Whether the engine can run an action.
     *
     * @param item Item id.
     * @param action Action key as produced by `actionKey`.
     */
    isAvailable(item: string, action: string): boolean {
        return !this.unavailable.has(`${item}:${action}`)
    }

    /**
     * Start receiving live snapshots of an item; replaces a previous watch.
     *
     * @param item Item id.
     * @returns An error message if the watch could not start.
     */
    async watch(item: string): Promise<string | null> {
        await this.unwatch()

        const seq = ++this.#watchSeq
        this.#watching += 1

        try {
            // Snapshots of a watch that was replaced in the meantime must not reach the state.
            const stop = await watchCalibration(item, snapshot => {
                if (seq === this.#watchSeq) this.#receive(snapshot)
            })

            if (seq === this.#watchSeq) {
                this.#stop = stop
            } else if (this.#watching === 1 && !this.#stop) {
                // The page left while the call was in flight and nothing newer took over, so stop the orphan.
                await stop()
            }

            return null
        } catch (error) {
            return toError(error).message
        } finally {
            this.#watching -= 1
        }
    }

    /** Stop the live snapshots and clear the live values. */
    async unwatch(): Promise<void> {
        this.#watchSeq += 1

        const stop = this.#stop
        this.#stop = null

        if (this.#frame) cancelAnimationFrame(this.#frame)
        this.#frame = 0
        this.#latest = null
        this.#resultSeen = false
        this.live = null

        try {
            // Without a handle the call may still be in flight; the sequence number lets it stop itself.
            if (stop) await stop()
            else await unwatchCalibration()
        } catch {
            // Nothing is left to stop.
        }
    }

    /**
     * The newest snapshot without reactivity, for canvas loops that run on their own animation frame.
     *
     * @returns The snapshot, or null when nothing is watched.
     */
    latest(): LiveSnapshot | null {
        return this.#latest
    }

    /** Keep the newest snapshot and publish it to the reactive state on the next animation frame. */
    #receive(snapshot: LiveSnapshot): void {
        this.#latest = snapshot

        if (this.#frame) return

        this.#frame = requestAnimationFrame(() => {
            this.#frame = 0
            this.live = this.#latest

            this.#watchResult()
        })
    }

    /** A finished job changed the calibration on the backend, so fetch it once per result. */
    #watchResult(): void {
        const result = this.live?.jobResult ?? null

        if (!result) {
            this.#resultSeen = false

            return
        }
        if (this.#resultSeen) return

        this.#resultSeen = true
        if (result.ok) void this.#refresh()
    }

    /**
     * Fetch the calibration again, after the backend changed it outside an edit. A running job is left alone,
     * and nothing happens before the first load.
     */
    async reload(): Promise<void> {
        if (this.loaded) await this.#refresh()
    }

    async #refresh(): Promise<void> {
        try {
            const calibration = await getCalibration()

            this.#confirmed = calibration
            if (this.#inFlight === 0) this.calibration = calibration
        } catch {
            // The next edit answers with the whole calibration anyway.
        }
    }

    /**
     * Start a calibration job on an item.
     *
     * @param item Item id.
     * @param kind What the job does.
     * @returns An error message if the job could not start.
     */
    async startJob(item: string, kind: JobKind): Promise<string | null> {
        try {
            await startCalibrationJob(item, kind)

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /**
     * Begin the step the running job waits with. Harmless when the headset's trigger was quicker.
     *
     * @returns An error message if the call failed.
     */
    async confirmStep(): Promise<string | null> {
        try {
            await confirmCalibrationStep()

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /**
     * Abandon the running job.
     *
     * @returns An error message if the call failed.
     */
    async cancelJob(): Promise<string | null> {
        try {
            await cancelCalibrationJob()

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /**
     * Restore an item to its calibration before the last job.
     *
     * @param item Item id.
     * @returns An error message if there is nothing to undo.
     */
    async undoJob(item: string): Promise<string | null> {
        try {
            const calibration = await undoCalibrationJob(item)

            this.#confirmed = calibration
            this.calibration = calibration

            return null
        } catch (error) {
            return toError(error).message
        }
    }
}

export const calibration = new CalibrationStore()
