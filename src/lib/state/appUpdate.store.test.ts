import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { UiSettings } from '../api/types'
import { app } from './app.svelte'
import { fetchLatestVersion } from './appUpdate'
import { AppUpdateStore } from './appUpdate.svelte'
import { DEFAULT_SETTINGS } from './settings'
import { settings } from './settings.svelte'

vi.mock('./appUpdate', async importActual => ({
    ...(await importActual<typeof import('./appUpdate')>()),
    fetchLatestVersion: vi.fn()
}))

const HOUR_MS = 60 * 60 * 1000

const latest = vi.mocked(fetchLatestVersion)

let store: AppUpdateStore

beforeEach(() => {
    vi.useFakeTimers()
    vi.spyOn(console, 'warn').mockImplementation(() => {})

    // The settings without the backend and the document
    settings.value = DEFAULT_SETTINGS
    vi.spyOn(settings, 'update').mockImplementation(async (patch: Partial<UiSettings>) => {
        settings.value = { ...settings.value, ...patch }

        return null
    })

    app.buildInfo = { embeddedSim: false, version: '0.1.0', startupError: null }
    latest.mockReset().mockResolvedValue('0.2.0')
    store = new AppUpdateStore()
})

afterEach(() => {
    store.stop()
    vi.useRealTimers()
    vi.restoreAllMocks()
})

describe('the check at the start', () => {
    it('opens the popup for a newer version, and closing it keeps the version known', async () => {
        await store.start()

        expect(store.newer).toBe('0.2.0')
        expect(store.popup).toBe(true)

        store.dismiss()
        expect(store.popup).toBe(false)
        expect(store.newer).toBe('0.2.0')
    })

    it('opens nothing when this is the newest version', async () => {
        latest.mockResolvedValue('0.1.0')
        await store.start()

        expect(store.newer).toBeNull()
        expect(store.outcome).toBe('latest')
        expect(store.popup).toBe(false)
    })

    it('finds the version without a popup when the user turned the popup off', async () => {
        settings.value = { ...DEFAULT_SETTINGS, updatePopup: false }
        await store.start()

        expect(store.newer).toBe('0.2.0')
        expect(store.popup).toBe(false)
    })

    it('does not go online when the user turned the check off', async () => {
        settings.value = { ...DEFAULT_SETTINGS, checkUpdates: false }
        await store.start()
        await vi.advanceTimersByTimeAsync(48 * HOUR_MS)

        expect(latest).not.toHaveBeenCalled()
    })

    it('says nothing about a failure', async () => {
        latest.mockRejectedValue(new Error('offline'))
        await store.start()

        expect(store.outcome).toBeNull()
        expect(store.checking).toBe(false)
        expect(store.popup).toBe(false)
    })
})

describe('the checks after it', () => {
    it('come once a day and open no popup, which could cover a running session', async () => {
        latest.mockResolvedValue('0.1.0')
        await store.start()

        latest.mockResolvedValue('0.2.0')
        await vi.advanceTimersByTimeAsync(23 * HOUR_MS)
        expect(latest).toHaveBeenCalledTimes(1)

        await vi.advanceTimersByTimeAsync(HOUR_MS)
        expect(latest).toHaveBeenCalledTimes(2)
        expect(store.newer).toBe('0.2.0')
        expect(store.popup).toBe(false)
    })

    it('come sooner after a failure', async () => {
        latest.mockRejectedValueOnce(new Error('offline'))
        await store.start()

        await vi.advanceTimersByTimeAsync(HOUR_MS)
        expect(latest).toHaveBeenCalledTimes(2)
        expect(store.newer).toBe('0.2.0')
    })

    it('end when the user turns them off, also during a check', async () => {
        const started = store.start()
        store.setAutomatic(false)
        await started
        await vi.advanceTimersByTimeAsync(48 * HOUR_MS)

        expect(settings.value.checkUpdates).toBe(false)
        expect(latest).toHaveBeenCalledTimes(1)
        expect(store.popup).toBe(false)
    })

    it('stay one a day after being turned off and on during a check', async () => {
        latest.mockResolvedValue('0.1.0')
        const started = store.start()
        store.setAutomatic(false)
        store.setAutomatic(true)
        await started

        expect(latest).toHaveBeenCalledTimes(1)

        await vi.advanceTimersByTimeAsync(24 * HOUR_MS)
        expect(latest).toHaveBeenCalledTimes(2)
    })
})

describe('a check the user asks for', () => {
    it('tells about a failure, and forgets it once a check works', async () => {
        latest.mockRejectedValueOnce(new Error('offline'))
        await store.checkNow()
        expect(store.outcome).toBe('failed')

        latest.mockResolvedValue('0.1.0')
        await store.checkNow()
        expect(store.outcome).toBe('latest')
    })

    it('works with the automatic checks off, and opens no popup', async () => {
        settings.value = { ...DEFAULT_SETTINGS, checkUpdates: false }
        await store.checkNow()

        expect(store.newer).toBe('0.2.0')
        expect(store.outcome).toBeNull()
        expect(store.popup).toBe(false)
    })

    it('joins one that is under way', async () => {
        await Promise.all([store.checkNow(), store.checkNow()])

        expect(latest).toHaveBeenCalledTimes(1)
    })
})
