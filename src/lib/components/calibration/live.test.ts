import { describe, expect, it } from 'vitest'
import type { LiveSnapshot } from '$lib/api/types'
import { liveAxis, sidesWithoutData } from './live'

const snapshot: LiveSnapshot = {
    item: 'gaze',
    sides: [
        { side: 'left', axes: [{ axis: 'x', filtered: 0.1, centered: 0.2, value: 0.3, clamped: 0.35, final: 0.4, active: true }] }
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
