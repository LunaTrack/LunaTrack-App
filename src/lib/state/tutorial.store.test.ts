import { beforeEach, describe, expect, it, vi } from 'vitest'
import { goto } from '$app/navigation'
import type { UiSettings } from '../api/types'
import { SETUP_PAGES } from '../tutorial/setup'
import { client } from './client.svelte'
import { DEFAULT_SETTINGS } from './settings'
import { settings } from './settings.svelte'
import { toasts } from './toast.svelte'
import { TutorialStore } from './tutorial.svelte'

const page = vi.hoisted(() => ({ url: new URL('http://localhost/settings/general') }))

vi.mock('$app/navigation', () => ({ goto: vi.fn() }))
vi.mock('$app/state', () => ({ page }))

beforeEach(() => {
    settings.value = DEFAULT_SETTINGS
    client.session = null
    toasts.items = []
    page.url = new URL('http://localhost/settings/general')
    vi.mocked(goto).mockReset().mockResolvedValue()

    // The settings without the backend and the document
    vi.spyOn(settings, 'update').mockImplementation(async (patch: Partial<UiSettings>) => {
        settings.value = { ...settings.value, ...patch }

        return null
    })
})

/** Pretend a tracker is connected, which finishes the first step. */
function connect(): void {
    client.session = {
        state: { kind: 'connected', capture: 'stopped', epoch: null },
        deviceId: 'a1b2c3d4e5f60718',
        deviceName: 'LunaTrack',
        encrypted: true
    }
}

/** A tutorial that is past the setup guide, at its first step. */
function started(): TutorialStore {
    const store = new TutorialStore()
    store.start()
    store.finishSetup()

    return store
}

describe('TutorialStore', () => {
    it('starts with the setup guide over the first page, forgetting an earlier run', () => {
        settings.value = { ...DEFAULT_SETTINGS, tutorial: 'done', tutorialStep: 'finish', tutorialMarks: { cameras: 'skipped' } }
        const store = new TutorialStore()

        expect(store.running).toBe(false)

        store.setupPage = 3
        store.start()

        expect(store.running).toBe(true)
        expect(store.settingUp).toBe(true)
        expect(store.setupPage).toBe(0)
        expect(settings.value.tutorialMarks).toEqual({})
        expect(goto).toHaveBeenCalledWith('/devices')

        store.finishSetup()

        expect(store.settingUp).toBe(false)
        expect(store.step.id).toBe('connect')
    })

    it('goes on with the setup guide after a restart', () => {
        // The phone part takes the user away from the PC, so the app may well be closed in between.
        new TutorialStore().start()

        expect(new TutorialStore().settingUp).toBe(true)
    })

    it('asks before the setup guide ends the tutorial', () => {
        const store = new TutorialStore()
        store.start()

        store.closeSetup()
        expect(store.asking).toBe(true)
        expect(store.settingUp).toBe(true)

        store.stop()
        expect(store.settingUp).toBe(false)
        expect(settings.value.tutorial).toBe('skipped')
    })

    it('opens the setup guide alone without starting or stopping the tutorial', () => {
        // The Devices page offers it when no tracker is found, to users who are done with the tutorial too.
        const store = new TutorialStore()

        store.openSetup()
        expect(store.settingUp).toBe(true)

        store.closeSetup()
        expect(store.settingUp).toBe(false)
        expect(store.asking).toBe(false)

        store.openSetup()
        store.finishSetup()
        expect(store.settingUp).toBe(false)
        expect(settings.value.tutorial).toBe('new')
    })

    it('goes back from the first step to the end of the setup guide, and returns to that step', () => {
        const store = started()

        store.back()
        expect(store.settingUp).toBe(true)
        expect(store.setupPage).toBe(SETUP_PAGES.length - 1)

        store.finishSetup()
        expect(store.settingUp).toBe(false)
        expect(store.step.id).toBe('connect')
    })

    it('goes on only once the step is finished', () => {
        const store = started()

        store.next()
        expect(store.step.id).toBe('connect')

        connect()
        store.next()

        expect(store.step.id).toBe('capture')
        expect(settings.value.tutorialMarks).toEqual({ connect: 'done' })
        expect(goto).toHaveBeenLastCalledWith('/tracking')
    })

    it('leaves an open page alone', () => {
        // Two steps share the Tracking page, and opening it again would only flash it and scroll it up.
        page.url = new URL('http://localhost/tracking')
        const store = new TutorialStore()

        store.select(2)

        expect(store.step.id).toBe('cameras')
        expect(goto).not.toHaveBeenCalled()
    })

    it('marks a skipped step and tells the user how to come back', () => {
        const store = started()

        store.skip()

        expect(store.step.id).toBe('capture')
        expect(store.states[0]).toBe('skipped')
        expect(toasts.items).toHaveLength(1)
    })

    it('asks before it stops, and keeps running until the answer', () => {
        const store = started()

        store.close()
        expect(store.asking).toBe(true)
        expect(store.running).toBe(true)

        store.stop()
        expect(store.asking).toBe(false)
        expect(settings.value.tutorial).toBe('skipped')
    })

    it('is ready to go on with a finished step, or one only the user can judge', () => {
        // Next is gold exactly then. Calibration may be passed before it is finished, but the app does not suggest it.
        const store = started()
        expect([store.ready, store.canNext]).toEqual([false, false])

        connect()
        expect([store.ready, store.canNext]).toEqual([true, true])

        store.select(2)
        expect(store.step.id).toBe('cameras')
        expect([store.ready, store.canNext]).toEqual([true, true])

        store.select(4)
        expect(store.step.id).toBe('calibrate')
        expect([store.ready, store.canNext]).toEqual([false, true])
    })

    it('ends without asking on the last step', () => {
        const store = started()
        store.select(6)

        store.close()

        expect(store.asking).toBe(false)
        expect(settings.value.tutorial).toBe('done')
    })

    it('finishes calibration with jobs that worked, not with ones that failed', () => {
        const store = started()
        store.select(4)

        store.noteJob({ kind: 'gazeAuto', ok: true, message: null })
        store.noteJob({ kind: 'eyelid', ok: false, message: 'no data' })
        expect(store.stepDone).toBe(false)

        store.noteJob({ kind: 'eyelid', ok: true, message: null })
        expect(store.stepDone).toBe(true)
    })
})
