import { describe, expect, it } from 'vitest'
import type { CaptureView, ModelKind, SessionState, TrackingState } from '../api/types'
import { pickBubble, type TourTarget } from './bubbles'
import { stepIndexOf, TUTORIAL_STEPS, type TutorialContext } from './steps'

const nothing: TutorialContext = {
    session: null,
    stats: null,
    tracking: null,
    cropped: new Set(),
    ledOn: false,
    calibrated: new Set()
}

const CROP_ROW: TourTarget[] = ['cropLed', 'cropStage', 'cropSave']

/** The bubble of a step while exactly these targets are on screen. */
const pick = (id: string, onScreen: TourTarget[], context: Partial<TutorialContext> = {}, read = 0, free = false) =>
    pickBubble(TUTORIAL_STEPS[stepIndexOf(id)].bubbles ?? [], { ...nothing, ...context }, new Set(onScreen), read, free)

const session = (state: SessionState) => ({ state, deviceId: 'a1b2c3d4e5f60718', deviceName: 'LunaTrack', encrypted: true })
const connected = (capture: CaptureView) => session({ kind: 'connected', capture, epoch: 1 })

/** A tracking state with the parts the bubbles read. */
const tracking = (kinds: ModelKind[], eye: string | null, face: string | null, sending = false) =>
    ({
        models: kinds.map(kind => ({ kind })),
        eye: { modelId: eye, state: eye === null ? 'off' : 'running' },
        face: { modelId: face },
        output: { enabled: sending }
    }) as TrackingState

describe('pickBubble', () => {
    it('shows nothing while no target is on screen', () => {
        for (const step of TUTORIAL_STEPS) expect(pick(step.id, []), step.id).toBeNull()
    })

    it('points inside a dialog rather than at the button behind it', () => {
        // Pair stays on screen behind the dialog it opened, and so does Crop.
        expect(pick('connect', ['devicePair', 'deviceKey'])?.target).toBe('deviceKey')
        expect(pick('cameras', ['crop0', 'crop1', 'crop2', ...CROP_ROW])?.target).toBe('cropLed')
        expect(pick('models', ['eyeDownload', 'eyeImport', 'faceImport', 'eyeFile'])?.target).toBe('eyeFile')
    })

    it('stops pointing at a button that was pressed', () => {
        expect(pick('connect', ['deviceConnect'])?.target).toBe('deviceConnect')
        expect(pick('connect', ['deviceConnect'], { session: session({ kind: 'connecting' }) })).toBeNull()

        expect(pick('capture', ['captureStart'], { session: connected('stopped') })?.target).toBe('captureStart')
        expect(pick('capture', ['captureStart'], { session: connected('starting') })).toBeNull()
        expect(pick('capture', ['captureStart'], { session: connected('running') })).toBeNull()
    })

    it('reads a row in order, and stays on its last bubble', () => {
        const row = [0, 1, 2, 9].map(read => pick('cameras', CROP_ROW, {}, read))

        expect(row.map(bubble => bubble?.target)).toEqual([...CROP_ROW, 'cropSave'])
        expect(row[0]?.place).toEqual({ index: 0, count: 3 })
        expect(row[3]?.place).toEqual({ index: 2, count: 3 })
    })

    it('is ready to go on from the brightness once the LED is on, and from the rest at any time', () => {
        // Next turns gold then. Without the LED nothing shows in the pictures that the rest of the row is about.
        expect(pick('cameras', CROP_ROW)?.ready).toBe(false)
        expect(pick('cameras', CROP_ROW, { ledOn: true })?.ready).toBe(true)

        for (const read of [1, 2]) expect(pick('cameras', CROP_ROW, {}, read)?.ready).toBe(true)
    })

    it('keeps the pictures lit while the crop window is used', () => {
        // The LED and the box are judged by what the pictures show, and the box by the example beside them.
        for (const read of [0, 1, 2]) {
            const bubble = pick('cameras', CROP_ROW, {}, read)

            expect([bubble?.target, ...(bubble?.lit ?? [])]).toEqual(expect.arrayContaining(['cropStage', 'cropModel']))
        }
    })

    it('keeps a live picture lit in a low window too, where less of the crop window can be', () => {
        for (const read of [0, 1, 2]) {
            const bubble = pick('cameras', CROP_ROW, {}, read)
            const left = [bubble?.target, ...(bubble?.litLess ?? [])]

            expect(left.some(target => target === 'cropStage' || target === 'cropModel')).toBe(true)
        }
    })

    it('gives the buttons under the picture from the crop on, when the user has met what they change', () => {
        const usable = [0, 1, 2].map(read => pick('cameras', CROP_ROW, {}, read)?.lit.includes('cropTools'))

        expect(usable).toEqual([false, true, true])
    })

    it('gives the whole crop window at its last instruction, and from the first on after one camera', () => {
        const again = { cropped: new Set([0]) }

        // The first camera is the one the user learns it with.
        expect([0, 1, 2].map(read => pick('cameras', CROP_ROW, {}, read)?.free)).toEqual([null, null, 'offered'])
        expect([0, 1, 2].map(read => pick('cameras', CROP_ROW, again, read)?.free)).toEqual(['offered', 'offered', 'offered'])

        // It then points at Save from wherever the user was, and says something else than the last instruction.
        const free = pick('cameras', CROP_ROW, again, 1, true)
        expect(free).toMatchObject({ target: 'cropSave', free: 'on', detail: null, place: { index: 2, count: 3 } })
        expect(free?.title()).not.toBe(pick('cameras', CROP_ROW, again, 2)?.title())

        // Outside the window it means nothing.
        expect(pick('cameras', ['crop0'], {}, 0, true)).toMatchObject({ target: 'crop0', free: null })
    })

    it('goes to the next camera whose crop is not saved, in any order', () => {
        const crops: TourTarget[] = ['crop0', 'crop1', 'crop2']

        expect(pick('cameras', crops)?.target).toBe('crop0')
        expect(pick('cameras', crops, { cropped: new Set([0]) })?.target).toBe('crop1')
        expect(pick('cameras', crops, { cropped: new Set([1]) })?.target).toBe('crop0')
        expect(pick('cameras', crops, { cropped: new Set([0, 1, 2]) })).toBeNull()
    })

    it('leads from the eye model to the face model', () => {
        const targets: TourTarget[] = ['eyeModel', 'eyeDownload', 'eyeImport', 'faceImport']

        const first = pick('models', targets, { tracking: tracking([], null, null) })
        expect(first?.target).toBe('eyeDownload')

        // Whoever has a model already imports it instead.
        expect(first?.lit).toContain('eyeImport')

        // A face model is no eye model.
        expect(pick('models', targets, { tracking: tracking(['babbleFace'], null, 'face') })?.target).toBe('eyeDownload')

        // Imported, but none is chosen.
        expect(pick('models', targets, { tracking: tracking(['etvrLeap'], null, null) })?.target).toBe('eyeModel')

        expect(pick('models', targets, { tracking: tracking(['etvrLeap'], 'eye', null) })?.target).toBe('faceImport')
        expect(pick('models', targets, { tracking: tracking(['etvrLeap', 'babbleFace'], 'eye', 'face') })).toBeNull()
    })

    it('leads from the gaze to the eyelids, through the list when another item is open', () => {
        const list: TourTarget[] = ['item:gaze', 'item:eyelid', 'item:brow']
        const gazeDone = { calibrated: new Set(['gazeAuto'] as const) }

        expect(pick('calibrate', [...list, 'auto:gaze'])?.target).toBe('auto:gaze')
        expect(pick('calibrate', [...list, 'auto:eyelid'], gazeDone)?.target).toBe('auto:eyelid')

        expect(pick('calibrate', [...list, 'auto:brow'])?.target).toBe('item:gaze')
        expect(pick('calibrate', [...list, 'auto:gaze'], gazeDone)?.target).toBe('item:eyelid')

        expect(pick('calibrate', [...list, 'auto:eyelid'], { calibrated: new Set(['gazeAuto', 'eyelid']) })).toBeNull()
    })

    it('points at the output switch only while it is known to be off', () => {
        // Before the first answer nobody knows, and a bubble that says turn it on could be wrong.
        expect(pick('output', ['output'])).toBeNull()
        expect(pick('output', ['output'], { tracking: tracking([], null, null) })?.target).toBe('output')
        expect(pick('output', ['output'], { tracking: tracking([], null, null, true) })).toBeNull()
    })
})
