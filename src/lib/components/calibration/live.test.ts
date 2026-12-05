import { describe, expect, it } from 'vitest'
import type { LiveSnapshot } from '$lib/api/types'
import { inactiveAxes, liveAxis, noDataLines, sidesWithoutData } from './live'

const snapshot: LiveSnapshot = {
    item: 'gaze',
    sides: [
        {
            side: 'left',
            axes: [{ axis: 'x', raw: 0.1, corrected: 0.1, centered: 0.2, mapped: 0.3, value: 0.35, final: 0.4, active: true }]
        }
    ],
    job: null,
    jobResult: null,
    inputSource: 'tracking'
}

/** The same snapshot, with the left side's only axis out of data. */
const noData: LiveSnapshot = {
    ...snapshot,
    sides: [{ side: 'left', axes: [{ ...snapshot.sides[0].axes[0], active: false }] }]
}

describe('liveAxis', () => {
    // Property: the values of the right item, side and axis are found.
    it('finds an axis of the watched item', () => {
        expect(liveAxis(snapshot, 'gaze', 'left', 'x')?.final).toBe(0.4)
    })

    // Property: a snapshot of another item never feeds a bar, which matters right after switching pages.
    it('ignores a snapshot of another item and unknown names', () => {
        expect(liveAxis(snapshot, 'eyelid', 'left', 'x')).toBeUndefined()
        expect(liveAxis(snapshot, 'gaze', 'right', 'x')).toBeUndefined()
        expect(liveAxis(snapshot, 'gaze', 'left', 'y')).toBeUndefined()
        expect(liveAxis(null, 'gaze', 'left', 'x')).toBeUndefined()
    })

    // Property: a frozen value of an axis without data is never shown as if it were live.
    it('hides an axis without data', () => {
        expect(liveAxis(noData, 'gaze', 'left', 'x')).toBeUndefined()
    })
})

describe('sidesWithoutData', () => {
    // Property: only sides with a dead axis are named.
    it('names the sides with no data', () => {
        expect(sidesWithoutData(snapshot, 'gaze')).toEqual([])
        expect(sidesWithoutData(noData, 'gaze')).toEqual(['left'])
    })

    // Property: right after switching pages or before the first snapshot, no warning flashes up.
    it('says nothing without a snapshot of this item', () => {
        expect(sidesWithoutData(noData, 'eyelid')).toEqual([])
        expect(sidesWithoutData(null, 'gaze')).toEqual([])
    })
})

describe('inactiveAxes', () => {
    // Property: the axes without data of the named side are named, and nothing else.
    it('names the axes of a side that have no data', () => {
        expect(inactiveAxes(noData, 'gaze', 'left')).toEqual(['x'])
        expect(inactiveAxes(snapshot, 'gaze', 'left')).toEqual([])
        expect(inactiveAxes(noData, 'gaze', 'right')).toEqual([])
    })

    // Property: nothing is named for another item or before a snapshot of this one.
    it('says nothing without a snapshot of this item', () => {
        expect(inactiveAxes(noData, 'eyelid', 'left')).toEqual([])
        expect(inactiveAxes(null, 'gaze', 'left')).toEqual([])
    })
})

describe('noDataLines', () => {
    // Property: when every side of the item shares a reason, one line for the whole item says it.
    it('gives one line for the whole item when all its sides share a reason', () => {
        const sides = [
            { side: 'left', reason: 'noModel' as const },
            { side: 'right', reason: 'noModel' as const }
        ]

        expect(noDataLines(sides, 2)).toEqual([{ reason: 'noModel', side: null }])
    })

    // Property: sides with different reasons get one line each, with the side named.
    it('gives one line per side when the reasons differ', () => {
        const sides = [
            { side: 'left', reason: 'camera' as const },
            { side: 'right', reason: 'notProvided' as const }
        ]

        expect(noDataLines(sides, 2)).toEqual([
            { reason: 'camera', side: 'left' },
            { reason: 'notProvided', side: 'right' }
        ])
    })

    // Property: a reason that covers only some sides is named per side, not for the whole item.
    it('names the sides of a partial reason, even when they share it', () => {
        const sides = [{ side: 'left', reason: 'notRunning' as const }]

        expect(noDataLines(sides, 2)).toEqual([{ reason: 'notRunning', side: 'left' }])
    })

    // Property: without a reason from the tracking state, the old wording is used for the lines that have none.
    it('keeps a line without a reason', () => {
        expect(noDataLines([{ side: 'left', reason: null }], 1)).toEqual([{ reason: null, side: null }])
    })
})
