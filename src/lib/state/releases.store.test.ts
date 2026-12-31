import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { getDeviceInfo } from '../api/commands'
import type { DeviceInfoView, SessionState, TrackingState, UiSettings } from '../api/types'
import { app } from './app.svelte'
import { client } from './client.svelte'
import { fetchLatestVersion, type Product } from './releases'
import { ReleaseStore } from './releases.svelte'
import { DEFAULT_SETTINGS } from './settings'
import { settings } from './settings.svelte'
import { tracking } from './tracking.svelte'

vi.mock('./releases', async importActual => ({
    ...(await importActual<typeof import('./releases')>()),
    fetchLatestVersion: vi.fn()
}))

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    getDeviceInfo: vi.fn()
}))

const HOUR_MS = 60 * 60 * 1000

/** Questions to GitHub in one check, one for each product. */
const CHECK = 3

const fetched = vi.mocked(fetchLatestVersion)
const deviceInfo = vi.mocked(getDeviceInfo)

let store: ReleaseStore

/** GitHub's newest releases, all of them 0.1.0 unless given. */
function release(versions: Partial<Record<Product, string>>) {
    fetched.mockImplementation(async product => versions[product] ?? '0.1.0')
}

/** The connected device answers with this firmware. */
function runs(c5Identity: string) {
    deviceInfo.mockResolvedValue({ c5Identity } as DeviceInfoView)
}

function session(state: SessionState) {
    client.session = { state, deviceId: 'a', deviceName: 'Luna', encrypted: true }
}

/** The eye slot runs a model of this version; the store reads nothing else of the state. */
function eyeModel(version: string | null) {
    tracking.state = { models: [{ id: 'm', version }], eye: { modelId: 'm' } } as TrackingState
}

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
    fetched.mockReset()
    release({ app: '0.2.0' })

    // No device, and an eye model that is not ours
    client.session = null
    deviceInfo.mockReset().mockRejectedValue(new Error('no device'))
    eyeModel(null)

    store = new ReleaseStore()
})

afterEach(() => {
    store.stop()
    vi.useRealTimers()
    vi.restoreAllMocks()
})

describe('the check at the start', () => {
    it('opens the popup for a newer version, and closing it keeps the version known', async () => {
        await store.start()

        expect(store.newer.app).toBe('0.2.0')
        expect(store.popup).toBe('app')

        store.dismiss()
        expect(store.popup).toBeNull()
        expect(store.newer.app).toBe('0.2.0')
    })

    it('opens nothing when this is the newest version', async () => {
        release({ app: '0.1.0' })
        await store.start()

        expect(store.newer.app).toBeNull()
        expect(store.outcome).toBe('latest')
        expect(store.popup).toBeNull()
    })

    it('finds the version without a popup when the user turned the popup off', async () => {
        settings.value = { ...DEFAULT_SETTINGS, updatePopup: false }
        await store.start()

        expect(store.newer.app).toBe('0.2.0')
        expect(store.popup).toBeNull()
    })

    it('does not go online when the user turned the check off', async () => {
        settings.value = { ...DEFAULT_SETTINGS, checkUpdates: false }
        await store.start()
        await vi.advanceTimersByTimeAsync(48 * HOUR_MS)

        expect(fetched).not.toHaveBeenCalled()
    })

    it('says nothing about a failure', async () => {
        fetched.mockRejectedValue(new Error('offline'))
        await store.start()

        expect(store.outcome).toBeNull()
        expect(store.checking).toBe(false)
        expect(store.popup).toBeNull()
    })
})

describe('the checks after it', () => {
    it('come once a day and open no popup, which could cover a running session', async () => {
        release({ app: '0.1.0' })
        await store.start()

        release({ app: '0.2.0' })
        await vi.advanceTimersByTimeAsync(23 * HOUR_MS)
        expect(fetched).toHaveBeenCalledTimes(CHECK)

        await vi.advanceTimersByTimeAsync(HOUR_MS)
        expect(fetched).toHaveBeenCalledTimes(2 * CHECK)
        expect(store.newer.app).toBe('0.2.0')
        expect(store.popup).toBeNull()
    })

    it('come sooner after a failure', async () => {
        fetched.mockRejectedValueOnce(new Error('offline'))
        await store.start()

        await vi.advanceTimersByTimeAsync(HOUR_MS)
        expect(fetched).toHaveBeenCalledTimes(2 * CHECK)
        expect(store.newer.app).toBe('0.2.0')
    })

    it('end when the user turns them off, also during a check', async () => {
        const started = store.start()
        store.setAutomatic(false)
        await started
        await vi.advanceTimersByTimeAsync(48 * HOUR_MS)

        expect(settings.value.checkUpdates).toBe(false)
        expect(fetched).toHaveBeenCalledTimes(CHECK)
        expect(store.popup).toBeNull()
    })

    it('stay one a day after being turned off and on during a check', async () => {
        release({ app: '0.1.0' })
        const started = store.start()
        store.setAutomatic(false)
        store.setAutomatic(true)
        await started

        expect(fetched).toHaveBeenCalledTimes(CHECK)

        await vi.advanceTimersByTimeAsync(24 * HOUR_MS)
        expect(fetched).toHaveBeenCalledTimes(2 * CHECK)
    })
})

describe('a check the user asks for', () => {
    it('tells about a failure, and forgets it once a check works', async () => {
        fetched.mockRejectedValueOnce(new Error('offline'))
        await store.checkNow()
        expect(store.outcome).toBe('failed')

        release({ app: '0.1.0' })
        await store.checkNow()
        expect(store.outcome).toBe('latest')
    })

    it('works with the automatic checks off, and opens no popup', async () => {
        settings.value = { ...DEFAULT_SETTINGS, checkUpdates: false }
        await store.checkNow()

        expect(store.newer.app).toBe('0.2.0')
        expect(store.outcome).toBeNull()
        expect(store.popup).toBeNull()
    })

    it('joins one that is under way', async () => {
        await Promise.all([store.checkNow(), store.checkNow()])

        expect(fetched).toHaveBeenCalledTimes(CHECK)
    })
})

describe('the firmware', () => {
    const connected: SessionState = { kind: 'connected', capture: 'stopped', epoch: null }

    beforeEach(() => {
        release({ firmware: '0.2.0' })
        runs('0.1.0+g1a2b3c4.3fa81c02')
    })

    it('is compared for a device that was connected before the start', async () => {
        session(connected)
        await store.start()

        expect(store.running.firmware).toBe('0.1.0')
        expect(store.newer.firmware).toBe('0.2.0')
        expect(store.popup).toBe('firmware')
    })

    it('opens its popup once the device connects, and not again for the next connection', async () => {
        await store.start()
        expect(store.popup).toBeNull()

        await store.deviceConnected()
        expect(store.popup).toBe('firmware')
        store.dismiss()

        store.deviceLost()
        expect(store.newer.firmware).toBeNull()

        await store.deviceConnected()
        expect(store.newer.firmware).toBe('0.2.0')
        expect(store.popup).toBeNull()
    })

    it('is up to date once the device is back from the update', async () => {
        await store.start()
        await store.deviceConnected()

        store.deviceLost()
        runs('0.2.0+g5d6e7f8.11223344')
        await store.deviceConnected()

        expect(store.newer.firmware).toBeNull()
        expect(store.popup).toBeNull()
    })

    it('ignores the answer of a connection that ended', async () => {
        let answer = (_: DeviceInfoView) => {}
        deviceInfo.mockReturnValueOnce(new Promise(resolve => (answer = resolve)))

        const reading = store.deviceConnected()
        store.deviceLost()
        answer({ c5Identity: '0.1.0+g1a2b3c4.3fa81c02' } as DeviceInfoView)
        await reading

        expect(store.running.firmware).toBeNull()
    })

    it('is not compared without a release number, as in the simulator', async () => {
        runs('sim-0.1.0.00000000')
        await store.start()
        await store.deviceConnected()

        expect(store.newer.firmware).toBeNull()
    })
})

describe('the eye model', () => {
    beforeEach(() => release({ leap: '1.1.0' }))

    it('is compared while it is the one in use', async () => {
        eyeModel('1.0.0')
        await store.start()

        expect(store.newer.leap).toBe('1.1.0')
        expect(store.popup).toBe('leap')

        eyeModel('1.1.0')
        expect(store.newer.leap).toBeNull()
        expect(store.popup).toBeNull()
    })

    it('gets no popup when an old one is chosen later', async () => {
        await store.start()
        eyeModel('1.0.0')

        expect(store.newer.leap).toBe('1.1.0')
        expect(store.popup).toBeNull()
    })

    it('is left alone when it is not a released LunaTrack-LEAP', async () => {
        await store.start()

        expect(store.newer.leap).toBeNull()
    })
})

describe('several at once', () => {
    it('open one popup after the other', async () => {
        release({ app: '0.2.0', firmware: '0.2.0', leap: '1.1.0' })
        runs('0.1.0+g1a2b3c4.3fa81c02')
        eyeModel('1.0.0')
        await store.start()
        await store.deviceConnected()

        const popups = []

        while (store.popup !== null) {
            popups.push(store.popup)
            store.dismiss()
        }

        expect(popups).toEqual(['app', 'firmware', 'leap'])
    })

    it('keep what was found when another question fails, and check again sooner', async () => {
        fetched.mockImplementation(async product => {
            if (product === 'leap') throw new Error('offline')

            return '0.2.0'
        })
        await store.start()

        expect(store.newer.app).toBe('0.2.0')

        await vi.advanceTimersByTimeAsync(HOUR_MS)
        expect(fetched).toHaveBeenCalledTimes(2 * CHECK)
    })
})
