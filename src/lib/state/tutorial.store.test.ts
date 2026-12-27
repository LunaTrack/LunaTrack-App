import { beforeEach, describe, expect, it, vi } from 'vitest'
import { goto } from '$app/navigation'
import type { TrackingState, UiSettings, VrStatus } from '../api/types'
import { tourTargets } from '../tutorial/targets'
import { client } from './client.svelte'
import { DEFAULT_SETTINGS } from './settings'
import { settings } from './settings.svelte'
import { tracking } from './tracking.svelte'
import { TutorialStore } from './tutorial.svelte'
import { vr } from './vr.svelte'

const page = vi.hoisted(() => ({ url: new URL('http://localhost/settings/general') }))

vi.mock('$app/navigation', () => ({ goto: vi.fn() }))
vi.mock('$app/state', () => ({ page }))

beforeEach(() => {
    settings.value = DEFAULT_SETTINGS
    client.session = null
    tracking.state = null
    tourTargets.clear()
    vr.status = null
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

/** Pretend SteamVR is running and connected, or not. */
function steamVr(connected: boolean): void {
    vr.status = { runtime: 'installed', connected } as VrStatus
}

/** Pretend targets are on screen; the instructions look at nothing but that they are there. */
function show(...targets: Parameters<typeof tourTargets.set>[0][]): void {
    for (const target of targets) tourTargets.set(target, {} as Element)
}

/** A tutorial that is past the setup guide, at the screen that opens its first step. */
function started(): TutorialStore {
    const store = new TutorialStore()
    store.start()
    store.finishSetup()

    return store
}

/** A tutorial whose user works on a step, on the step's page. */
async function working(index: number, path: string): Promise<TutorialStore> {
    const store = started()

    page.url = new URL(path, 'http://localhost')
    store.select(index)
    await store.begin()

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

    it('goes on with the tutorial after the setup guide of the Devices page', () => {
        // Someone who sets up a tracker there is as new to the rest as someone who started the tutorial.
        for (const state of ['new', 'skipped'] as const) {
            settings.value = { ...DEFAULT_SETTINGS, tutorial: state, tutorialMarks: { capture: 'skipped' } }
            const store = new TutorialStore()

            store.openSetup()
            expect(store.running).toBe(false)

            store.finishSetup()
            expect([store.settingUp, store.running, store.step.id], state).toEqual([false, true, 'connect'])
            expect(settings.value.tutorialMarks).toEqual({})
        }
    })

    it('only closes the setup guide of the Devices page for those who left it or finished the tutorial', () => {
        const store = new TutorialStore()

        store.openSetup()
        store.closeSetup()
        expect([store.settingUp, store.asking, store.running]).toEqual([false, false, false])

        settings.value = { ...DEFAULT_SETTINGS, tutorial: 'done' }
        store.openSetup()
        store.finishSetup()
        expect([store.settingUp, store.running]).toEqual([false, false])
    })

    it('opens each step with its screen, and changes the page only once the user starts', async () => {
        const store = started()
        connect()
        vi.mocked(goto).mockClear()

        // The first step is finished before it began, so there is nothing to start.
        expect(store.opening).toEqual({ kind: 'done', index: 0 })

        store.next()
        expect(store.opening).toEqual({ kind: 'start', index: 1 })
        expect(settings.value.tutorialMarks).toEqual({ connect: 'done' })
        expect(goto).not.toHaveBeenCalled()

        await store.begin()
        expect(store.opening).toBeNull()
        expect(goto).toHaveBeenLastCalledWith('/tracking')
    })

    it('goes on only once the step is finished', () => {
        const store = started()

        store.next()
        expect(store.step.id).toBe('connect')

        connect()
        store.next()
        expect(store.step.id).toBe('capture')
    })

    it('is over once the work of a started step is done, but not while the user looks at another', async () => {
        // The row of icons goes on by itself then, which must not take a screen away from someone who reads it.
        const store = await working(0, '/devices')
        expect(store.over).toBe(false)

        store.peek(3)
        connect()
        expect(store.over).toBe(false)

        store.dismiss()
        expect(store.over).toBe(true)

        store.close()
        expect(store.over).toBe(false)
    })

    it('leaves an open page alone', async () => {
        // Two steps share the Tracking page, and opening it again would only flash it and scroll it up.
        await working(1, '/tracking')
        vi.mocked(goto).mockClear()

        await working(1, '/tracking')

        expect(vi.mocked(goto).mock.calls).toEqual([['/devices']])
    })

    it('marks a skipped step, and keeps the mark of one that was done before', () => {
        const store = started()

        store.skip()
        expect(store.step.id).toBe('capture')
        expect(store.states[0]).toBe('skipped')

        settings.value = { ...settings.value, tutorialMarks: { capture: 'done' } }
        store.skip()
        expect(settings.value.tutorialMarks.capture).toBe('done')
    })

    it('marks a step as done that the user did before the tutorial, without SteamVR', () => {
        const store = started()
        store.select(2)
        steamVr(false)
        expect(store.opening?.kind).toBe('vr')

        store.already()
        expect(store.step.id).toBe('models')
        expect(store.states[2]).toBe('done')
    })

    it('asks before it stops, and keeps running until the answer', () => {
        const store = started()

        store.close()
        expect(store.opening?.kind).toBe('stop')
        expect(store.running).toBe(true)

        // Anything but Skip goes on where the user was.
        store.dismiss()
        expect(store.opening).toEqual({ kind: 'start', index: 0 })

        store.close()
        store.stop()
        expect(store.opening).toBeNull()
        expect(settings.value.tutorial).toBe('skipped')
    })

    it('shows the screen of the step that is looked at, and goes back to the work', async () => {
        page.url = new URL('http://localhost/tracking')
        steamVr(true)
        const store = await working(2, '/tracking')
        show('crop0')

        store.peek(2)
        expect(store.opening).toEqual({ kind: 'resume', index: 2 })

        store.peek(3)
        expect(store.opening).toEqual({ kind: 'look', index: 3 })

        // The same icon once more closes it, and the step is where it was.
        store.peek(3)
        expect(store.opening).toBeNull()
        expect(store.instruction?.target).toBe('crop0')
    })

    it('starts a step the user moves to, unless it needs SteamVR first', async () => {
        const store = started()

        store.peek(3)
        await store.move(3)
        expect([store.step.id, store.opening]).toEqual(['models', null])

        await store.move(2)
        expect(store.opening).toEqual({ kind: 'vr', index: 2 })

        steamVr(true)
        expect(store.opening).toEqual({ kind: 'start', index: 2 })
    })

    it('does not start a step the user left while its page was opening', async () => {
        const store = started()
        let opened = () => {}
        vi.mocked(goto).mockReturnValue(new Promise(resolve => (opened = resolve)))
        store.select(1)

        const begun = store.begin()
        expect(store.starting).toBe(true)

        store.select(3)
        opened()
        await begun

        expect(store.starting).toBe(false)
        expect(store.opening).toEqual({ kind: 'start', index: 3 })
    })

    it('waits for SteamVR where a step needs it, also when it closes during the work', async () => {
        for (const index of [2, 4]) {
            const store = started()
            store.select(index)

            // Not known yet counts as not there, so Start does not flash up before the first answer.
            vr.status = null
            expect(store.opening?.kind).toBe('vr')

            steamVr(false)
            expect(store.opening?.kind).toBe('vr')

            steamVr(true)
            await store.begin()
            expect(store.opening).toBeNull()

            // Once it is back, the work goes on without another press.
            steamVr(false)
            expect(store.opening?.kind).toBe('vr')

            steamVr(true)
            expect(store.opening).toBeNull()
        }
    })

    it('has an instruction only for a started step, on its page', async () => {
        const store = started()
        page.url = new URL('http://localhost/devices')
        show('devicePair')

        expect(store.instruction).toBeNull()

        await store.begin()
        expect(store.instruction?.target).toBe('devicePair')

        page.url = new URL('http://localhost/tracking')
        const elsewhere = new TutorialStore()
        vi.mocked(goto).mockRejectedValue(new Error('taken over'))
        await elsewhere.begin()

        expect(elsewhere.atPage).toBe(false)
        expect(elsewhere.instruction).toBeNull()
    })

    it('goes from camera to camera as their crops are saved, and starts over when the step is chosen again', async () => {
        steamVr(true)
        show('crop0', 'crop1', 'crop2')
        const store = await working(2, '/tracking')

        store.noteCrop(0)
        expect(store.instruction?.target).toBe('crop1')
        expect(store.parts).toEqual([1, 0, 0])

        store.noteCrop(1)
        store.noteCrop(2)
        expect(store.instruction).toBeNull()

        steamVr(true)
        store.select(2)
        await store.begin()
        expect(store.instruction?.target).toBe('crop0')
    })

    it('ends the cameras with their settings, which the user may leave as they are', async () => {
        steamVr(true)
        show('crop0', 'crop1', 'crop2', 'cameraSettings')
        const store = await working(2, '/tracking')

        store.noteCrop(0)
        store.noteCrop(1)
        expect(store.instruction?.target).toBe('crop2')

        store.noteCrop(2)
        expect(store.instruction).toMatchObject({ target: 'cameraSettings', extra: true })
        expect(store.parts).toEqual([1, 1, 1])

        // The step waits there, or nobody would get to read it. A SteamVR that closes no longer matters.
        steamVr(false)
        expect([store.over, store.opening]).toEqual([false, null])

        store.next()
        expect(settings.value.tutorialMarks.cameras).toBe('done')
        expect(store.step.id).toBe('models')
    })

    it('counts the instructions of the crop window towards the camera', async () => {
        steamVr(true)
        show('crop0', 'cropLed', 'cropFlips', 'cropStage', 'cropModel', 'cropSave')
        const store = await working(2, '/tracking')

        store.noteCrop(0)
        store.read(2)

        expect(store.parts).toEqual([1, 0.4, 0])
    })

    it('goes back from the whole crop window to where the user was, and starts over with the next camera', async () => {
        steamVr(true)
        show('cropLed', 'cropFlips', 'cropStage', 'cropModel', 'cropSave')
        const store = await working(2, '/tracking')

        store.read(1)
        store.workFreely(true)
        expect(store.instruction).toMatchObject({ target: 'cropSave', free: 'on' })

        store.workFreely(false)
        expect(store.instruction?.target).toBe('cropFlips')

        // The highlight reads from the start once the window is closed.
        store.workFreely(true)
        store.read(0)
        expect(store.instruction).toMatchObject({ target: 'cropLed', free: null })
    })

    it('suggests the face model once the eyes are tracked, and lets the user pass it', async () => {
        const models = (face: string | null) => {
            tracking.state = {
                models: [{ kind: 'etvrLeap' }],
                eye: { modelId: 'eye', state: 'running' },
                face: { modelId: face },
                output: { enabled: false },
                outputStatus: { sending: false }
            } as TrackingState
        }

        // Even with the eyes set up before, the step opens for the face.
        models(null)
        show('eyeImport', 'faceImport')
        const store = await working(3, '/settings/tracking')

        expect(store.instruction).toMatchObject({ target: 'faceImport', extra: true })
        expect(store.over).toBe(false)

        store.next()
        expect(settings.value.tutorialMarks.models).toBe('done')

        // With both there, nothing is left.
        store.select(3)
        models('face')
        expect(store.opening?.kind).toBe('done')
    })

    it('keeps the highlight off until the next step, and still knows what to do', async () => {
        // The row of icons offers to turn it on again, which only makes sense while there is something to highlight.
        steamVr(true)
        const store = await working(2, '/tracking')
        show('crop0')

        store.highlighting = false
        store.noteCrop(1)
        expect(store.highlighting).toBe(false)
        expect(store.instruction?.target).toBe('crop0')

        store.skip()
        expect(store.highlighting).toBe(true)
    })

    it('ends without asking on the last step', () => {
        const store = started()
        store.select(6)
        expect(store.opening).toEqual({ kind: 'finish', index: 6 })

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
