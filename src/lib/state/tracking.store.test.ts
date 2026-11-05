import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { getTrackingState, getTrackingStats, importModel } from '../api/commands'
import type { SlotStats, TrackingState, TrackingStats } from '../api/types'
import { POLL_MS, TrackingStore } from './tracking.svelte'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    getTrackingState: vi.fn(),
    getTrackingStats: vi.fn(),
    importModel: vi.fn()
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
    models: [],
    eye: slot,
    face: slot,
    flips: { leftX: false, leftY: false, rightX: false, rightY: false },
    axes: []
}

const stage = { meanMs: 1, p95Ms: 2 }
const slotStats: SlotStats = {
    prepare: stage,
    run: stage,
    adapter: stage,
    frameAge: stage,
    inputHz: 30,
    processedHz: 24,
    dropped: 0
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
