import { describe, expect, it } from 'vitest'
import type { CaptureView, SessionView, StatsView, TrackingState } from '../api/types'
import {
    hasExtra,
    isAtStep,
    stepAfter,
    stepIndexOf,
    stepStates,
    TUTORIAL_STEPS,
    type StepId,
    type TutorialContext
} from './steps'

const nothing: TutorialContext = {
    session: null,
    stats: null,
    tracking: null,
    cropped: new Set(),
    ledOn: false,
    calibrated: new Set()
}

const session = (capture: CaptureView): SessionView => ({
    state: { kind: 'connected', capture, epoch: 1 },
    deviceId: 'a1b2c3d4e5f60718',
    deviceName: 'LunaTrack',
    encrypted: true
})

/** Statistics with one decoded rate for all cameras; the steps read nothing else of them. */
const stats = (decodeFps: number) => ({ streams: [{ decodeFps }, { decodeFps }, { decodeFps }] }) as StatsView

/** A tracking state with the parts the steps read. */
const tracking = (eye: 'off' | 'running', output: boolean) =>
    ({ eye: { state: eye }, output: { enabled: output }, outputStatus: { sending: false } }) as TrackingState

const step = (id: StepId) => TUTORIAL_STEPS[stepIndexOf(id)]

describe('TUTORIAL_STEPS', () => {
    it('finds nothing finished before anything is known', () => {
        // The stores are empty until the first answers; the tutorial must not show checks for them.
        for (const each of TUTORIAL_STEPS) expect(each.done?.(nothing) ?? false, each.id).toBe(false)
    })

    it('has ids that differ, since the settings keep steps by them', () => {
        expect(new Set(TUTORIAL_STEPS.map(each => each.id)).size).toBe(TUTORIAL_STEPS.length)
    })

    it('finishes connecting with a connection, whatever capture does', () => {
        expect(step('connect').done?.({ ...nothing, session: session('stopped') })).toBe(true)
        expect(step('connect').done?.({ ...nothing, session: { ...session('stopped'), state: { kind: 'connecting' } } })).toBe(
            false
        )
    })

    it('finishes capture only once pictures arrive', () => {
        // A capture that runs without a picture is the problem this step is there to notice.
        expect(step('capture').done?.({ ...nothing, session: session('running'), stats: stats(0) })).toBe(false)
        expect(step('capture').done?.({ ...nothing, session: session('stopped'), stats: stats(30) })).toBe(false)
        expect(step('capture').done?.({ ...nothing, session: session('running'), stats: stats(30) })).toBe(true)
    })

    it('finishes the models with a running eye model, and the output with the switch', () => {
        // Nothing goes out without a model, and someone who skipped the models must still get past the output.
        expect(step('models').done?.({ ...nothing, tracking: tracking('off', false) })).toBe(false)
        expect(step('models').done?.({ ...nothing, tracking: tracking('running', false) })).toBe(true)
        expect(step('output').done?.({ ...nothing, tracking: tracking('running', false) })).toBe(false)
        expect(step('output').done?.({ ...nothing, tracking: tracking('off', true) })).toBe(true)
    })

    it('finishes calibration only with both the gaze and the eyelids', () => {
        expect(step('calibrate').done?.({ ...nothing, calibrated: new Set(['gazeAuto']) })).toBe(false)
        expect(step('calibrate').done?.({ ...nothing, calibrated: new Set(['gazeAuto', 'eyelid']) })).toBe(true)
    })

    it('finishes the cameras with the crop of all three', () => {
        expect(step('cameras').done?.({ ...nothing, cropped: new Set([0, 2]) })).toBe(false)
        expect(step('cameras').done?.({ ...nothing, cropped: new Set([0, 1, 2]) })).toBe(true)
    })

    it('counts as many parts as it takes to finish', () => {
        // The bar under the name would otherwise be full too early, or never.
        const all = { ...nothing, cropped: new Set([0, 1, 2]), calibrated: new Set(['gazeAuto', 'eyelid'] as const) }

        for (const each of TUTORIAL_STEPS) {
            if (!each.parts) continue

            expect(each.parts.done(nothing), each.id).toBe(0)
            expect(each.parts.done(all), each.id).toBe(each.parts.count)
        }
    })

    it('needs SteamVR for the cameras and the calibration, until they are finished', () => {
        // A SteamVR that closes after the work is done must not hold the user back.
        expect(TUTORIAL_STEPS.filter(each => each.vr).map(each => each.id)).toEqual(['cameras', 'calibrate'])

        expect(step('cameras').vr?.needed({ ...nothing, cropped: new Set([0, 1]) })).toBe(true)
        expect(step('cameras').vr?.needed({ ...nothing, cropped: new Set([0, 1, 2]) })).toBe(false)

        expect(step('calibrate').vr?.needed({ ...nothing, calibrated: new Set(['gazeAuto']) })).toBe(true)
        expect(step('calibrate').vr?.needed({ ...nothing, calibrated: new Set(['gazeAuto', 'eyelid']) })).toBe(false)
    })
})

describe('hasExtra', () => {
    it('is the face model, once the eyes are tracked without one', () => {
        const state = (eye: 'off' | 'running', face: string | null) => ({
            ...nothing,
            tracking: { eye: { state: eye }, face: { modelId: face } } as TrackingState
        })

        expect(hasExtra(step('models'), state('off', null))).toBe(false)
        expect(hasExtra(step('models'), state('running', null))).toBe(true)
        expect(hasExtra(step('models'), state('running', 'face'))).toBe(false)
        expect(hasExtra(step('capture'), nothing)).toBe(false)
    })
})

describe('stepAfter', () => {
    it('goes to the next step the user has not been at', () => {
        expect(stepAfter(0, { connect: 'done' })).toBe(1)

        // Back at the skipped cameras from the output, the user returns there.
        expect(stepAfter(2, { connect: 'done', capture: 'done', cameras: 'done', models: 'done', calibrate: 'skipped' })).toBe(5)
    })

    it('ends at the last step', () => {
        expect(stepAfter(5, { output: 'done' })).toBe(6)
        expect(stepAfter(6, {})).toBe(6)
    })
})

describe('stepIndexOf', () => {
    it('starts over for a step it does not know', () => {
        // The settings may come from a version with other steps, or from before the first start.
        expect(stepIndexOf('models')).toBe(3)
        expect(stepIndexOf('')).toBe(0)
        expect(stepIndexOf('gone')).toBe(0)
    })
})

describe('isAtStep', () => {
    it('counts the pages of the step, and everywhere for the last one', () => {
        expect(isAtStep(step('calibrate'), '/calibration/eyelid')).toBe(true)
        expect(isAtStep(step('models'), '/settings/general')).toBe(false)
        expect(isAtStep(step('models'), '/settings/tracking')).toBe(true)
        expect(isAtStep(step('finish'), '/devices')).toBe(true)
    })
})

describe('stepStates', () => {
    it('shows what the app sees over how the step was left', () => {
        // The eye model runs now, so the skipped models step is done; the cameras stay skipped.
        const states = stepStates(
            4,
            { connect: 'done', cameras: 'skipped', models: 'skipped' },
            { ...nothing, tracking: tracking('running', false) }
        )

        expect(states).toEqual(['done', 'open', 'skipped', 'done', 'current', 'open', 'open'])
    })
})
