import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { getConfig, readConfig, saveConfig, setConfig } from '$lib/api/commands'
import type { ConfigItem } from '$lib/api/types'
import { bandWatch } from '$lib/state/bandWatch.svelte'
import { TARGET_GLOBAL } from '$lib/state/config'
import { config } from '$lib/state/config.svelte'
import { toasts } from '$lib/state/toast.svelte'
import { DP } from '../settings/params'
import { DeviceForm } from './deviceForm'

vi.mock('$lib/api/commands', async importActual => ({
    ...(await importActual<typeof import('$lib/api/commands')>()),
    getConfig: vi.fn(),
    readConfig: vi.fn(),
    saveConfig: vi.fn(),
    setConfig: vi.fn()
}))

const BAND_5 = 0
const BAND_24 = 1

const item = (param: number, value: number): ConfigItem => ({ param, target: TARGET_GLOBAL, value })
const failure = { reason: 'TIMEOUT', detail: null, text: 'no answer' }

/** What each `SET` carried, by parameter. */
const sets = () => vi.mocked(setConfig).mock.calls.map(([, items]) => items.map(entry => entry.param))

/** Which command ran when, to tell a save before the band change from one after it. */
const order = () =>
    [
        ...vi.mocked(setConfig).mock.invocationCallOrder.map(at => ({ at, name: 'set' })),
        ...vi.mocked(saveConfig).mock.invocationCallOrder.map(at => ({ at, name: 'save' }))
    ]
        .sort((a, b) => a.at - b.at)
        .map(call => call.name)

async function loadedForm(): Promise<DeviceForm> {
    vi.mocked(getConfig).mockResolvedValueOnce([
        item(DP.WIFI_BAND, BAND_5),
        item(DP.WIFI_TX_POWER, 18),
        item(DP.STATUS_LED_BRIGHTNESS, 50)
    ])
    config.device.forgetUnsaved()
    await config.device.load()

    return new DeviceForm()
}

beforeEach(() => {
    vi.useFakeTimers()
    vi.mocked(getConfig).mockReset()
    vi.mocked(readConfig).mockReset()
    vi.mocked(saveConfig).mockReset().mockResolvedValue()
    vi.mocked(setConfig)
        .mockReset()
        .mockImplementation(async (_domain, items) => items)
    bandWatch.clear()
    toasts.items = []
})

afterEach(() => vi.useRealTimers())

describe('Save', () => {
    it('applies, saves on the device and says so', async () => {
        const form = await loadedForm()
        form.draft.edit(DP.STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 10)

        expect(await form.apply()).toBeNull()
        expect(saveConfig).toHaveBeenCalledTimes(1)
        expect(form.unsaved).toBe(false)
        expect(toasts.items.map(toast => toast.tone)).toEqual(['info'])
    })

    it('stays possible after the save failed, without another edit', async () => {
        const form = await loadedForm()
        vi.mocked(saveConfig).mockRejectedValueOnce(failure)
        form.draft.edit(DP.STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 10)

        expect(await form.apply()).toEqual(failure)
        expect(form.draft.dirty).toBe(false)
        expect(form.unsaved).toBe(true)
        expect(toasts.items).toEqual([])

        expect(await form.apply()).toBeNull()
        expect(setConfig).toHaveBeenCalledTimes(1)
        expect(form.unsaved).toBe(false)
    })
})

describe('Save with a band change', () => {
    /** Change the band, the power and the status LED, and wait until the device has answered with `band`. */
    async function changeBand(band: number): Promise<DeviceForm> {
        const form = await loadedForm()
        vi.mocked(readConfig).mockResolvedValue([item(DP.WIFI_BAND, band)])

        form.editBand(BAND_24)
        form.draft.edit(DP.WIFI_TX_POWER, TARGET_GLOBAL, 19)
        form.draft.edit(DP.STATUS_LED_BRIGHTNESS, TARGET_GLOBAL, 10)

        expect(await form.apply()).toBeNull()
        expect(form.unsaved).toBe(false)

        return form
    }

    it('saves everything else first, and the band once the device has answered on it', async () => {
        const form = await changeBand(BAND_24)

        expect(sets()).toEqual([[DP.STATUS_LED_BRIGHTNESS], [DP.WIFI_BAND, DP.WIFI_TX_POWER]])
        expect(order()).toEqual(['set', 'save', 'set'])

        await vi.advanceTimersByTimeAsync(3000)

        expect(order()).toEqual(['set', 'save', 'set', 'save'])
        expect(bandWatch.change?.phase).toBe('switched')
        expect(form.unsaved).toBe(false)
    })

    it('saves the power when the device went back to the old band', async () => {
        const form = await changeBand(BAND_5)
        await vi.advanceTimersByTimeAsync(3000)

        expect(bandWatch.change?.phase).toBe('reverted')
        expect(order()).toEqual(['set', 'save', 'set', 'save'])
        expect(form.unsaved).toBe(false)
    })

    it('reports a save of the band that failed, and leaves Save to try again', async () => {
        const form = await changeBand(BAND_24)
        vi.mocked(saveConfig).mockRejectedValueOnce(failure)
        await vi.advanceTimersByTimeAsync(3000)

        expect(toasts.items.map(toast => toast.tone)).toEqual(['error'])
        expect(form.unsaved).toBe(true)
    })
})
