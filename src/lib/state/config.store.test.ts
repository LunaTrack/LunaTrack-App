import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getConfig, saveConfig, setConfig, setRoiScale } from '../api/commands'
import type { ConfigError, ConfigItem } from '../api/types'
import { PARAM_WILDCARD } from './config'
import { ConfigDraft, ConfigStore } from './config.svelte'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    getConfig: vi.fn(),
    saveConfig: vi.fn(),
    setConfig: vi.fn(),
    setRoiScale: vi.fn()
}))

const GAIN = 0x19
const BRIGHTNESS = 0x1a

const item = (param: number, value: number): ConfigItem => ({ param, target: 0, value })
const refusal = (reason: string, detail: number | null): ConfigError => ({ reason, detail, text: reason })

/** A store holding gain 20 and brightness 0 of camera 0, as the device confirmed them. */
async function loaded(): Promise<ConfigStore> {
    vi.mocked(getConfig).mockResolvedValueOnce([item(GAIN, 20), item(BRIGHTNESS, 0)])

    const store = new ConfigStore('capture')
    await store.load()
    vi.mocked(getConfig).mockClear()

    return store
}

beforeEach(() => {
    vi.mocked(getConfig).mockReset()
    vi.mocked(saveConfig).mockReset()
    vi.mocked(setConfig).mockReset()
    vi.mocked(setRoiScale).mockReset()
})

describe('Apply', () => {
    it('adopts the value the device answers, not the one asked for', async () => {
        const store = await loaded()
        const draft = new ConfigDraft(store)
        vi.mocked(setConfig).mockResolvedValueOnce([item(GAIN, 32)])

        draft.edit(GAIN, 0, 33)
        await draft.apply()

        expect(draft.dirty).toBe(false)
        expect(store.value(GAIN, 0)).toBe(32)
    })

    it('goes back to the last confirmed value on INVALID_PARAM and names the field, without asking the device', async () => {
        const store = await loaded()
        const draft = new ConfigDraft(store)
        vi.mocked(setConfig).mockRejectedValueOnce(refusal('INVALID_PARAM', 1))

        draft.edit(BRIGHTNESS, 0, 5)
        draft.edit(GAIN, 0, 99)
        const failure = await draft.apply()

        expect(failure?.reason).toBe('INVALID_PARAM')
        expect(draft.value(GAIN, 0)).toBe(20)
        expect(store.errorOf(GAIN, 0)).toBe('INVALID_PARAM')
        expect(store.errorOf(BRIGHTNESS, 0)).toBeNull()
        expect(getConfig).not.toHaveBeenCalled()
    })

    it('reads the device again after FAILED, since earlier entries may have applied', async () => {
        const store = await loaded()
        const draft = new ConfigDraft(store)
        vi.mocked(setConfig).mockRejectedValueOnce(refusal('FAILED', 1))
        vi.mocked(getConfig).mockResolvedValueOnce([item(BRIGHTNESS, 5), item(GAIN, 20)])

        draft.edit(BRIGHTNESS, 0, 5)
        draft.edit(GAIN, 0, 40)
        await draft.apply()

        expect(getConfig).toHaveBeenCalledOnce()
        expect(store.value(BRIGHTNESS, 0)).toBe(5)
        expect(store.value(GAIN, 0)).toBe(20)
        expect(store.error?.reason).toBe('FAILED')
    })

    it('keeps the failure on screen when the read after a TIMEOUT fails too', async () => {
        const store = await loaded()
        vi.mocked(setConfig).mockRejectedValueOnce(refusal('TIMEOUT', null))
        vi.mocked(getConfig).mockRejectedValueOnce(refusal('LOCAL', null))

        await store.apply([item(GAIN, 40)])

        expect(store.error?.reason).toBe('TIMEOUT')
    })
})

describe('reconnecting with edits', () => {
    it('keeps an edit the device does not hold, and drops one it now does', async () => {
        const store = await loaded()
        const draft = new ConfigDraft(store)

        draft.edit(GAIN, 0, 32)
        draft.edit(BRIGHTNESS, 0, 5)

        vi.mocked(getConfig).mockResolvedValueOnce([item(GAIN, 32), item(BRIGHTNESS, 1)])
        await store.load()

        expect(draft.edited(GAIN, 0)).toBe(false)
        expect(draft.edited(BRIGHTNESS, 0)).toBe(true)
        expect(draft.value(BRIGHTNESS, 0)).toBe(5)

        vi.mocked(setConfig).mockResolvedValueOnce([item(BRIGHTNESS, 5)])
        await draft.apply()

        expect(vi.mocked(setConfig).mock.calls[0][1]).toEqual([item(BRIGHTNESS, 5)])
    })
})

describe('unsaved values', () => {
    /** A store with gain changed from 20 to 32 on camera 0. */
    async function changed(): Promise<ConfigStore> {
        const store = await loaded()

        vi.mocked(setConfig).mockResolvedValueOnce([item(GAIN, 32)])
        await store.apply([item(GAIN, 32)])

        return store
    }

    it('starts with none, and a change to the same value makes none', async () => {
        const store = await loaded()

        expect(store.hasUnsaved()).toBe(false)

        vi.mocked(setConfig).mockResolvedValueOnce([item(GAIN, 20)])
        await store.apply([item(GAIN, 20)])

        expect(store.hasUnsaved()).toBe(false)
    })

    it('ends when the value changes back', async () => {
        const store = await changed()

        expect(store.hasUnsaved()).toBe(true)

        vi.mocked(setConfig).mockResolvedValueOnce([item(GAIN, 20)])
        await store.apply([item(GAIN, 20)])

        expect(store.hasUnsaved()).toBe(false)
    })

    it('ends when a read finds the old value, as after a restart, and not otherwise', async () => {
        const store = await changed()

        vi.mocked(getConfig).mockResolvedValueOnce([item(GAIN, 32)])
        await store.load()
        expect(store.hasUnsaved()).toBe(true)

        vi.mocked(getConfig).mockResolvedValueOnce([item(GAIN, 20)])
        await store.load()
        expect(store.hasUnsaved()).toBe(false)
    })

    it('ends only for what a save covers, and not when the save fails', async () => {
        const store = await changed()
        const camera = [{ param: PARAM_WILDCARD, target: 0 }]
        const other = [{ param: PARAM_WILDCARD, target: 1 }]

        expect(store.hasUnsaved(camera)).toBe(true)
        expect(store.hasUnsaved(other)).toBe(false)

        vi.mocked(saveConfig).mockRejectedValueOnce(refusal('FAILED', null))
        await store.save(camera)
        expect(store.hasUnsaved()).toBe(true)

        vi.mocked(saveConfig).mockResolvedValueOnce(undefined)
        await store.save(other)
        expect(store.hasUnsaved()).toBe(true)

        vi.mocked(saveConfig).mockResolvedValueOnce(undefined)
        await store.save(camera)
        expect(store.hasUnsaved()).toBe(false)
    })

    it('ends with a save of the whole domain', async () => {
        const store = await changed()

        vi.mocked(saveConfig).mockResolvedValueOnce(undefined)
        await store.save([])

        expect(store.hasUnsaved()).toBe(false)
    })
})

describe('reads', () => {
    it('does not bring back an older value when a change lands during the read', async () => {
        const store = await loaded()
        let answer = (_items: ConfigItem[]) => {}
        vi.mocked(getConfig).mockImplementationOnce(() => new Promise(resolve => (answer = resolve)))
        vi.mocked(setConfig).mockResolvedValueOnce([item(GAIN, 40)])

        const reading = store.load()
        await store.apply([item(GAIN, 40)])
        answer([item(GAIN, 20), item(BRIGHTNESS, 7)])
        await reading

        expect(store.value(GAIN, 0)).toBe(40)
        expect(store.value(BRIGHTNESS, 0)).toBe(7)
    })

    it('ends a load failure on the next good load, but not an Apply failure', async () => {
        const store = await loaded()

        vi.mocked(getConfig).mockRejectedValueOnce(refusal('LOCAL', null))
        await store.load()
        expect(store.error?.reason).toBe('LOCAL')

        vi.mocked(getConfig).mockResolvedValueOnce([])
        await store.load()
        expect(store.error).toBeNull()

        vi.mocked(setConfig).mockRejectedValueOnce(refusal('DENIED', null))
        await store.apply([item(GAIN, 40)])
        vi.mocked(getConfig).mockResolvedValueOnce([])
        await store.load()
        expect(store.error?.reason).toBe('DENIED')
    })
})

describe('crop scale', () => {
    const result = (setError: ConfigError | null, restartError: ConfigError | null = null) => ({
        values: null,
        setError,
        restartError
    })

    it('reads the device again after FAILED, since the scale may have applied', async () => {
        const store = await loaded()
        vi.mocked(setRoiScale).mockResolvedValueOnce(result(refusal('FAILED', null)))
        vi.mocked(getConfig).mockResolvedValueOnce([])

        const failure = await store.setScale(0, 1, 208, 128)

        expect(failure?.reason).toBe('FAILED')
        expect(getConfig).toHaveBeenCalledOnce()
    })

    it('does not read again after a refusal or a failed restart, which left the values known', async () => {
        const store = await loaded()

        vi.mocked(setRoiScale).mockResolvedValueOnce(result(refusal('INVALID_PARAM', 0)))
        await store.setScale(0, 1, 999, 128)

        vi.mocked(setRoiScale).mockResolvedValueOnce(result(null, refusal('TIMEOUT', null)))
        const failure = await store.setScale(0, 1, 208, 128)

        expect(failure?.reason).toBe('TIMEOUT')
        expect(getConfig).not.toHaveBeenCalled()
    })
})

describe('immediate values', () => {
    it('shows the value at once and then what the device made of it', async () => {
        const store = await loaded()
        vi.mocked(setConfig).mockResolvedValueOnce([item(GAIN, 32)])

        store.setLive(0, [item(GAIN, 33)])
        expect(store.value(GAIN, 0)).toBe(33)

        await store.settled()
        expect(store.value(GAIN, 0)).toBe(32)
    })

    it('goes back to the confirmed value after a refusal', async () => {
        const store = await loaded()
        vi.mocked(setConfig).mockRejectedValueOnce(refusal('INVALID_PARAM', 0))

        store.setLive(0, [item(GAIN, 99)])
        await store.settled()

        expect(store.value(GAIN, 0)).toBe(20)
        expect(store.errorOf(GAIN, 0)).toBe('INVALID_PARAM')
    })

    it('does not let an answer overwrite a newer value that waits to go out', async () => {
        const store = await loaded()
        const answers: ((items: ConfigItem[]) => void)[] = []
        vi.mocked(setConfig).mockImplementation(() => new Promise(resolve => answers.push(resolve)))

        store.setLive(0, [item(GAIN, 30)])
        store.setLive(0, [item(GAIN, 50)])
        answers[0]([item(GAIN, 30)])
        await vi.waitFor(() => expect(setConfig).toHaveBeenCalledTimes(2))

        // The second request is still open, so only the overlay can show 50 here.
        expect(store.value(GAIN, 0)).toBe(50)

        answers[1]([item(GAIN, 50)])
        await store.settled()
        expect(store.value(GAIN, 0)).toBe(50)
    })
})
