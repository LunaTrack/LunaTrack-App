import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getUiSettings, setUiSettings } from '../api/commands'
import type { UiSettings } from '../api/types'
import { DEFAULT_SETTINGS } from './settings'
import { SettingsStore } from './settings.svelte'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    getUiSettings: vi.fn(),
    setUiSettings: vi.fn()
}))

/** A call of the backend that the test answers. */
interface Call {
    sent: UiSettings
    answer: (stored: UiSettings) => void
    fail: (error: Error) => void
}

let saves: Call[] = []

/** Let the pending promises of a save finish. */
async function settle(): Promise<void> {
    for (let i = 0; i < 10; i++) await Promise.resolve()
}

/** A store that leaves the document alone. */
function newStore(): SettingsStore {
    const store = new SettingsStore()
    vi.spyOn(store, 'apply').mockImplementation(() => {})

    return store
}

beforeEach(() => {
    saves = []
    vi.mocked(getUiSettings).mockReset()
    vi.mocked(setUiSettings)
        .mockReset()
        .mockImplementation(sent => new Promise((answer, fail) => saves.push({ sent, answer, fail })))
})

describe('SettingsStore.update', () => {
    // Property: one save runs at a time, and changes made meanwhile go out together after it, newest values first in line.
    it('sends the changes in order, one save at a time', async () => {
        const store = newStore()

        const first = store.update({ fontScale: 1.1 })
        await settle()
        const second = store.update({ fontScale: 1.2 })
        const third = store.update({ reduceMotion: true })
        await settle()

        expect(saves).toHaveLength(1)

        saves[0].answer(saves[0].sent)
        await settle()

        expect(saves).toHaveLength(2)
        expect(saves[1].sent).toMatchObject({ fontScale: 1.2, reduceMotion: true })

        saves[1].answer(saves[1].sent)

        expect(await Promise.all([first, second, third])).toEqual([null, null, null])
        expect(setUiSettings).toHaveBeenCalledTimes(2)
    })

    // Property: the answer to an older save never takes back a newer change, and the newest answer is kept as normalized.
    it('keeps a newer change when an older save is answered', async () => {
        const store = newStore()

        void store.update({ fontScale: 1.1 })
        await settle()
        const second = store.update({ fontScale: 9 })
        saves[0].answer({ ...DEFAULT_SETTINGS, fontScale: 1.1 })
        await settle()

        expect(store.value.fontScale).toBe(9)

        saves[1].answer({ ...DEFAULT_SETTINGS, fontScale: 1.3 })
        await second

        expect(store.value.fontScale).toBe(1.3)
    })

    // Property: a failed save tells its caller, keeps the change, and does not stop the next save.
    it('goes on after a failed save', async () => {
        const store = newStore()

        const first = store.update({ fontScale: 1.1 })
        await settle()
        const second = store.update({ reduceMotion: true })
        saves[0].fail(new Error('disk full'))
        await settle()

        expect(await first).toBe('disk full')
        expect(saves[1].sent).toMatchObject({ fontScale: 1.1, reduceMotion: true })

        saves[1].answer(saves[1].sent)
        expect(await second).toBeNull()
    })
})

describe('SettingsStore.load', () => {
    // Property: a load waits for the save under way, and its answer does not take back a change made while it was read.
    it('neither overtakes a save nor takes back a newer change', async () => {
        const store = newStore()
        let answerLoad = (_: UiSettings): void => {}
        vi.mocked(getUiSettings).mockReturnValueOnce(new Promise(resolve => (answerLoad = resolve)))

        void store.update({ fontScale: 1.1 })
        const load = store.load()
        await settle()
        expect(getUiSettings).not.toHaveBeenCalled()

        saves[0].answer(saves[0].sent)
        await settle()
        expect(getUiSettings).toHaveBeenCalledTimes(1)

        void store.update({ fontScale: 1.2 })
        answerLoad({ ...DEFAULT_SETTINGS, fontScale: 1.1 })
        await load

        expect(store.value.fontScale).toBe(1.2)
    })
})
