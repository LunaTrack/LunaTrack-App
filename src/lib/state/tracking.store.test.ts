import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
    downloadLeapModel,
    getTrackingState,
    getTrackingStats,
    importModel,
    selectCheekModel,
    setOutputSettings,
    setTrackingPaused
} from '../api/commands'
import type { OutputSettings, SlotStats, TrackingSlot, TrackingState, TrackingStats } from '../api/types'
import { m } from '$lib/paraglide/messages'
import { calibration } from './calibration.svelte'
import { POLL_MS, TrackingStore } from './tracking.svelte'
import { toasts } from './toast.svelte'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    downloadLeapModel: vi.fn(),
    getTrackingState: vi.fn(),
    getTrackingStats: vi.fn(),
    importModel: vi.fn(),
    selectCheekModel: vi.fn(),
    setOutputSettings: vi.fn(),
    setTrackingPaused: vi.fn()
}))

const slot = {
    modelId: null,
    processor: 'auto' as const,
    cpuThreads: 4,
    state: 'off' as const,
    error: null,
    provider: null,
    gpuError: null
}

const state: TrackingState = {
    usable: true,
    paused: false,
    models: [],
    eye: slot,
    face: slot,
    cheekModelId: null,
    cheekError: null,
    axes: [],
    calibrationSwap: { count: 0, slot: null, restored: false },
    eyelidReset: false,
    gazeReset: false,
    output: { enabled: false, host: '127.0.0.1', port: 8888, prefix: '' },
    outputStatus: { sending: false, rateHz: 0, error: null }
}

const stage = { meanMs: 1, p95Ms: 2 }
const slotStats: SlotStats = {
    prepare: stage,
    run: stage,
    adapter: stage,
    frameAge: stage,
    inputHz: 30,
    processedHz: 24,
    dropped: 0,
    gazeRefused: null,
    cheekRuns: null
}
const stats: TrackingStats = { eye: slotStats, face: slotStats }

/** Let the pending promises of a poll or an action finish. */
async function settle(): Promise<void> {
    for (let i = 0; i < 5; i++) await Promise.resolve()
}

describe('TrackingStore.watch', () => {
    beforeEach(() => {
        vi.useFakeTimers()
        vi.mocked(getTrackingState).mockReset().mockResolvedValue(state)
        vi.mocked(getTrackingStats).mockReset().mockResolvedValue(stats)
        vi.mocked(importModel).mockReset()
    })

    afterEach(() => {
        vi.useRealTimers()
    })

    // Property: several watchers share one poll; it runs while any of them lives and stops with the last one.
    it('polls once for all watchers and stops with the last', async () => {
        const store = new TrackingStore()

        const stopFirst = store.watch()
        const stopSecond = store.watch()
        await settle()

        expect(getTrackingState).toHaveBeenCalledTimes(1)

        vi.advanceTimersByTime(POLL_MS)
        await settle()
        expect(getTrackingState).toHaveBeenCalledTimes(2)

        stopFirst()
        vi.advanceTimersByTime(POLL_MS)
        await settle()
        expect(getTrackingState).toHaveBeenCalledTimes(3)

        stopSecond()
        vi.advanceTimersByTime(POLL_MS * 3)
        await settle()
        expect(getTrackingState).toHaveBeenCalledTimes(3)
    })

    // Property: calling a stop function twice does not end someone else's watch.
    it('ignores a second call of the same stop function', async () => {
        const store = new TrackingStore()

        const stopFirst = store.watch()
        store.watch()
        stopFirst()
        stopFirst()
        await settle()

        vi.advanceTimersByTime(POLL_MS)
        await settle()
        expect(getTrackingState).toHaveBeenCalledTimes(2)
    })

    // Property: the poll fills the state and the statistics.
    it('keeps the state and the statistics it reads', async () => {
        const store = new TrackingStore()

        const stop = store.watch()
        await settle()

        expect(store.state).toEqual(state)
        expect(store.stats).toEqual(stats)

        stop()
    })
})

describe('TrackingStore actions', () => {
    beforeEach(() => {
        vi.mocked(importModel).mockReset()
    })

    // Property: a cancelled file dialog changes nothing, not even the error on screen.
    it('keeps the state and the error when the import is cancelled', async () => {
        const store = new TrackingStore()
        store.state = state
        store.error = 'an earlier error'
        store.errorSlot = 'face'

        vi.mocked(importModel).mockResolvedValueOnce(null)
        await store.importModel('babbleFace')

        expect(store.state).toBe(state)
        expect(store.error).toBe('an earlier error')
        expect(store.errorSlot).toBe('face')
    })

    // Property: a failed action shows its message in the group of its slot.
    it('shows a failure in the slot the action was for', async () => {
        const store = new TrackingStore()

        vi.mocked(importModel).mockRejectedValueOnce("this file isn't an ETVR LEAP model: it needs an input of 1 x 1 x 112 x 112")
        await store.importModel('etvrLeap')

        expect(store.error).toBe("this file isn't an ETVR LEAP model: it needs an input of 1 x 1 x 112 x 112")
        expect(store.errorSlot).toBe('eye')
    })

    // Property: a successful action replaces the state and clears the error.
    it('takes the returned state and clears the error', async () => {
        const store = new TrackingStore()
        store.error = 'old'
        store.errorSlot = 'eye'

        vi.mocked(importModel).mockResolvedValueOnce(state)
        await store.importModel('etvrNext')

        expect(store.state).toBe(state)
        expect(store.error).toBeNull()
        expect(store.errorSlot).toBeNull()
    })
})

describe('TrackingStore.setPaused', () => {
    beforeEach(() => {
        vi.mocked(setTrackingPaused).mockReset()
    })

    // Property: the wish reaches the backend, and its new state is kept.
    it('sends the wish and takes the returned state', async () => {
        const store = new TrackingStore()
        const paused = { ...state, paused: true }

        vi.mocked(setTrackingPaused).mockResolvedValueOnce(paused)
        await store.setPaused(true)

        expect(setTrackingPaused).toHaveBeenCalledWith(true)
        expect(store.state).toBe(paused)
    })

    // Property: a failure reaches the caller and changes nothing in the store.
    it('rejects on a failure', async () => {
        const store = new TrackingStore()
        store.state = state

        vi.mocked(setTrackingPaused).mockRejectedValueOnce(new Error('no backend'))
        await expect(store.setPaused(true)).rejects.toThrow('no backend')

        expect(store.state).toBe(state)
        expect(store.error).toBeNull()
    })
})

describe('TrackingStore.downloadLeap', () => {
    beforeEach(() => {
        vi.mocked(downloadLeapModel).mockReset()
    })

    afterEach(() => {
        vi.restoreAllMocks()
    })

    // Property: the buttons in three places start one download between them, and are busy until it ends.
    it('downloads once at a time and tells when the model is there', async () => {
        const info = vi.spyOn(toasts, 'info').mockImplementation(() => {})
        const store = new TrackingStore()
        const next = { ...state, eye: { ...slot, modelId: 'model1' } }
        store.error = 'an earlier error'

        let finish = (_: TrackingState): void => {}
        vi.mocked(downloadLeapModel).mockReturnValueOnce(new Promise(resolve => (finish = resolve)))

        const first = store.downloadLeap()
        await store.downloadLeap()
        expect(downloadLeapModel).toHaveBeenCalledTimes(1)
        expect(store.downloading).toBe(true)
        expect(info).not.toHaveBeenCalled()

        finish(next)
        await first
        expect(store.downloading).toBe(false)
        expect(store.state).toBe(next)
        expect(store.error).toBeNull()
        expect(info).toHaveBeenCalledWith(m.track_leap_done())
    })

    // Property: a failure says what the user can do, changes nothing, and lets them try again.
    it('tells why it failed', async () => {
        const error = vi.spyOn(toasts, 'error').mockImplementation(() => {})
        const store = new TrackingStore()
        store.state = state

        const cases = [
            ['there is no release yet', m.track_leap_no_release()],
            ["GitHub can't be reached: io: timed out", m.track_leap_unreachable()],
            ['the downloaded file is damaged', m.track_leap_failed({ error: 'the downloaded file is damaged' })]
        ]

        for (const [reason, shown] of cases) {
            vi.mocked(downloadLeapModel).mockRejectedValueOnce(reason)
            await store.downloadLeap()

            expect(error).toHaveBeenLastCalledWith(shown)
        }

        expect(store.state).toBe(state)
        expect(store.downloading).toBe(false)
    })
})

describe('TrackingStore.selectCheekModel', () => {
    beforeEach(() => {
        vi.mocked(selectCheekModel).mockReset()
    })

    // Property: the choice reaches the backend, and its new state is kept.
    it('sends the choice and takes the returned state', async () => {
        const store = new TrackingStore()
        const chosen = { ...state, cheekModelId: 'model2' }

        vi.mocked(selectCheekModel).mockResolvedValueOnce(chosen)
        await store.selectCheekModel('model2')

        expect(selectCheekModel).toHaveBeenCalledWith('model2')
        expect(store.state).toBe(chosen)
    })

    // Property: a refused choice shows in the face group, since that is where it is made.
    it('shows a refused choice in the face group', async () => {
        const store = new TrackingStore()

        vi.mocked(selectCheekModel).mockRejectedValueOnce("the cheek puff model can't be the face model itself")
        await store.selectCheekModel('model1')

        expect(store.error).toBe("the cheek puff model can't be the face model itself")
        expect(store.errorSlot).toBe('face')
    })
})

describe('TrackingStore calibration swaps', () => {
    /** The state with its calibration swap set. */
    const swapped = (count: number, swapSlot: TrackingSlot | null = 'eye', restored = false): TrackingState => ({
        ...state,
        calibrationSwap: { count, slot: swapSlot, restored }
    })

    beforeEach(() => {
        vi.useFakeTimers()
        vi.mocked(getTrackingStats).mockReset().mockResolvedValue(stats)
        vi.mocked(getTrackingState).mockReset()
        vi.mocked(importModel).mockReset()
    })

    afterEach(() => {
        vi.useRealTimers()
        vi.restoreAllMocks()
    })

    // Property: the first state only sets the count, so a swap that happened before the page opened is not announced.
    it('announces nothing for the first read', async () => {
        const reload = vi.spyOn(calibration, 'reload').mockResolvedValue()
        const info = vi.spyOn(toasts, 'info').mockImplementation(() => {})
        vi.mocked(getTrackingState).mockResolvedValue(swapped(3))

        const store = new TrackingStore()
        const stop = store.watch()
        await settle()

        expect(reload).not.toHaveBeenCalled()
        expect(info).not.toHaveBeenCalled()

        stop()
    })

    // Property: a new count reloads the calibration and tells the user once; a repeat of the same count does nothing.
    it('reloads and announces a new swap once', async () => {
        const reload = vi.spyOn(calibration, 'reload').mockResolvedValue()
        const info = vi.spyOn(toasts, 'info').mockImplementation(() => {})
        vi.mocked(getTrackingState).mockResolvedValue(swapped(0, null))

        const store = new TrackingStore()
        const stop = store.watch()
        await settle()

        vi.mocked(getTrackingState).mockResolvedValue(swapped(1, 'eye', true))
        vi.advanceTimersByTime(POLL_MS)
        await settle()

        expect(reload).toHaveBeenCalledTimes(1)
        expect(info).toHaveBeenCalledTimes(1)
        expect(info).toHaveBeenLastCalledWith(m.track_eye_swap_saved())

        vi.advanceTimersByTime(POLL_MS)
        await settle()

        expect(reload).toHaveBeenCalledTimes(1)
        expect(info).toHaveBeenCalledTimes(1)

        stop()
    })

    // Property: a swap that an action reports is announced as well, with the face wording when the face slot changed.
    it('announces a swap from an action with the wording of its slot', async () => {
        const reload = vi.spyOn(calibration, 'reload').mockResolvedValue()
        const info = vi.spyOn(toasts, 'info').mockImplementation(() => {})

        const store = new TrackingStore()
        store.state = swapped(0, null)
        vi.mocked(importModel).mockResolvedValueOnce(swapped(0, null))
        await store.importModel('babbleFace')
        expect(info).not.toHaveBeenCalled()

        vi.mocked(importModel).mockResolvedValueOnce(swapped(1, 'face', false))
        await store.importModel('babbleFace')

        expect(reload).toHaveBeenCalledTimes(1)
        expect(info).toHaveBeenCalledTimes(1)
        expect(info).toHaveBeenLastCalledWith(m.track_face_swap_defaults())
    })

    // Property: a poll that began before an action finished neither puts the old state back nor announces the swap again.
    it('drops a poll that an action overtook', async () => {
        const reload = vi.spyOn(calibration, 'reload').mockResolvedValue()
        const info = vi.spyOn(toasts, 'info').mockImplementation(() => {})
        vi.mocked(getTrackingState).mockResolvedValue(swapped(0, null))

        const store = new TrackingStore()
        const stop = store.watch()
        await settle()

        let answerPoll = (_: TrackingState): void => {}
        vi.mocked(getTrackingState).mockReturnValueOnce(new Promise(resolve => (answerPoll = resolve)))
        vi.advanceTimersByTime(POLL_MS)

        const chosen = swapped(1, 'eye')
        vi.mocked(importModel).mockResolvedValueOnce(chosen)
        await store.importModel('etvrLeap')
        answerPoll(swapped(0, null))
        await settle()

        expect(store.state).toBe(chosen)

        vi.mocked(getTrackingState).mockResolvedValue(swapped(1, 'eye'))
        vi.advanceTimersByTime(POLL_MS)
        await settle()

        expect(info).toHaveBeenCalledTimes(1)
        expect(reload).toHaveBeenCalledTimes(1)

        stop()
    })

    // Property: a slow read holds the next ones back instead of piling up, and polling goes on after it, also when it fails.
    it('reads one at a time', async () => {
        let failPoll = (_: Error): void => {}
        vi.mocked(getTrackingState).mockReturnValueOnce(new Promise((_, reject) => (failPoll = reject)))

        const store = new TrackingStore()
        const stop = store.watch()
        vi.advanceTimersByTime(POLL_MS * 3)
        await settle()
        expect(getTrackingState).toHaveBeenCalledTimes(1)

        vi.mocked(getTrackingState).mockResolvedValue(swapped(0, null))
        failPoll(new Error('no answer'))
        await settle()
        expect(store.error).toBe('no answer')

        vi.advanceTimersByTime(POLL_MS)
        await settle()
        expect(getTrackingState).toHaveBeenCalledTimes(2)
        expect(store.error).toBeNull()

        stop()
    })
})

describe('TrackingStore.setOutput', () => {
    const output: OutputSettings = { enabled: true, host: '192.168.1.5', port: 9000, prefix: '' }

    beforeEach(() => {
        vi.mocked(setOutputSettings).mockReset()
    })

    // Property: a successful change replaces the state with the one returned and clears the error.
    it('takes the returned state and clears the error', async () => {
        const store = new TrackingStore()
        store.error = 'an earlier error'
        store.errorSlot = 'output'

        const next: TrackingState = { ...state, output }
        vi.mocked(setOutputSettings).mockResolvedValueOnce(next)
        await store.setOutput(output)

        expect(setOutputSettings).toHaveBeenCalledWith(output)
        expect(store.state).toBe(next)
        expect(store.error).toBeNull()
        expect(store.errorSlot).toBeNull()
    })

    // Property: a rejected value shows its message in the output group, and the stored state stays as it was.
    it('shows a rejected value in the output group', async () => {
        const store = new TrackingStore()
        store.state = state

        vi.mocked(setOutputSettings).mockRejectedValueOnce('the port must be from 1 to 65535')
        await store.setOutput({ ...output, port: 0 })

        expect(store.error).toBe('the port must be from 1 to 65535')
        expect(store.errorSlot).toBe('output')
        expect(store.state).toBe(state)
    })
})
