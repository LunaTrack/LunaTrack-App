import { describe, expect, it } from 'vitest'
import type { AxisAvailability, AxisAvailabilityView, TrackingState } from '../api/types'
import { availabilityOf, itemProvided, kindsOfSlot, noDataReason, slotOfKind } from './tracking'

/** A state whose axes are given as (item, side, axis, availability) rows. */
function stateWith(rows: [string, string, string, AxisAvailability][]): TrackingState {
    const axes: AxisAvailabilityView[] = rows.map(([item, side, axis, availability]) => ({ item, side, axis, availability }))

    const slot = {
        modelId: null,
        processor: 'auto' as const,
        cpuThreads: 4,
        state: 'off' as const,
        error: null,
        provider: null,
        gpuError: null
    }

    return {
        usable: true,
        paused: false,
        models: [],
        eye: slot,
        face: slot,
        calibrationSwap: { count: 0, slot: null, restored: false },
        cheekModelId: null,
        cheekError: null,
        eyelidReset: false,
        gazeReset: false,
        output: { enabled: false, host: '127.0.0.1', port: 8888, prefix: '' },
        outputStatus: { sending: false, rateHz: 0, error: null },
        axes
    }
}

describe('availabilityOf', () => {
    // Property: the row of the named item, side and axis is the one found; anything else is unknown.
    it('finds the row of an axis and nothing else', () => {
        const state = stateWith([['gaze', 'left', 'x', 'provided']])

        expect(availabilityOf(state, 'gaze', 'left', 'x')).toBe('provided')
        expect(availabilityOf(state, 'gaze', 'right', 'x')).toBeNull()
        expect(availabilityOf(state, 'gaze', 'left', 'y')).toBeNull()
        expect(availabilityOf(null, 'gaze', 'left', 'x')).toBeNull()
    })
})

describe('noDataReason', () => {
    // Property: with no state yet, nothing is explained and the old general message applies.
    it('has no reason without a state', () => {
        expect(noDataReason(null, 'gaze', 'left', ['x'])).toBeNull()
    })

    // Property: no axis to explain gives no reason.
    it('has no reason without axes', () => {
        const state = stateWith([['gaze', 'left', 'x', 'noModel']])

        expect(noDataReason(state, 'gaze', 'left', [])).toBeNull()
    })

    // Property: each single availability maps to its own reason.
    it('names the reason of a single axis', () => {
        const cases: [AxisAvailability, ReturnType<typeof noDataReason>][] = [
            ['notProvided', 'notProvided'],
            ['noModel', 'noModel'],
            ['notRunning', 'notRunning'],
            ['provided', 'camera']
        ]

        for (const [availability, reason] of cases) {
            const state = stateWith([['brow', 'left', 'amount', availability]])

            expect(noDataReason(state, 'brow', 'left', ['amount'])).toBe(reason)
        }
    })

    // Property: all notProvided gives notProvided.
    it('gives notProvided when every axis is not provided', () => {
        const state = stateWith([
            ['brow', 'left', 'amount', 'notProvided'],
            ['brow', 'left', 'other', 'notProvided']
        ])

        expect(noDataReason(state, 'brow', 'left', ['amount', 'other'])).toBe('notProvided')
    })

    // Property: a model that gives something but leaves this axis silent is a camera problem, even when other axes
    // are not provided.
    it('prefers camera over notProvided when mixed', () => {
        const state = stateWith([
            ['gaze', 'left', 'x', 'provided'],
            ['gaze', 'left', 'y', 'notProvided']
        ])

        expect(noDataReason(state, 'gaze', 'left', ['x', 'y'])).toBe('camera')
    })

    // Property: while tracking is paused, the pause explains a silent axis, not the camera; a missing model still comes
    // first, since resuming would not help it.
    it('names the pause instead of the camera', () => {
        const state = {
            ...stateWith([
                ['gaze', 'left', 'x', 'provided'],
                ['brow', 'left', 'amount', 'noModel']
            ]),
            paused: true
        }

        expect(noDataReason(state, 'gaze', 'left', ['x'])).toBe('paused')
        expect(noDataReason(state, 'brow', 'left', ['amount'])).toBe('noModel')
    })

    // Property: a missing model outranks the other reasons, since it is the one the user can fix first.
    it('prefers noModel and notRunning over the others', () => {
        const state = stateWith([
            ['gaze', 'left', 'x', 'noModel'],
            ['gaze', 'left', 'y', 'provided'],
            ['gaze', 'left', 'z', 'notRunning'],
            ['gaze', 'left', 'w', 'notProvided']
        ])

        expect(noDataReason(state, 'gaze', 'left', ['x', 'y', 'z', 'w'])).toBe('noModel')
        expect(noDataReason(state, 'gaze', 'left', ['y', 'z', 'w'])).toBe('notRunning')
    })
})

describe('itemProvided', () => {
    // Property: an item none of the models gives is not provided; one with any provided axis is.
    it('is false only when every row is not provided', () => {
        const state = stateWith([
            ['brow', 'left', 'amount', 'notProvided'],
            ['brow', 'right', 'amount', 'notProvided'],
            ['eyelid', 'left', 'openness', 'noModel']
        ])

        expect(itemProvided(state, 'brow')).toBe(false)
        expect(itemProvided(state, 'eyelid')).toBe(true)
    })

    // Property: an item with no rows, and anything before the state is known, counts as provided.
    it('counts an item without rows and an unknown state as provided', () => {
        const state = stateWith([])

        expect(itemProvided(state, 'unknown')).toBe(true)
        expect(itemProvided(null, 'brow')).toBe(true)
    })
})

describe('kindsOfSlot', () => {
    // Property: each slot lists the model kinds it takes, and each kind maps back to its slot.
    it('lists the kinds of each slot and maps kinds back', () => {
        expect(kindsOfSlot('eye')).toEqual(['etvrLeap', 'etvrNext'])
        expect(kindsOfSlot('face')).toEqual(['babbleFace'])

        for (const kind of kindsOfSlot('eye')) expect(slotOfKind(kind)).toBe('eye')
        for (const kind of kindsOfSlot('face')) expect(slotOfKind(kind)).toBe('face')
    })
})
