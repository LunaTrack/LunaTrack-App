import { describe, expect, it } from 'vitest'
import type { LiveSnapshot } from '$lib/api/types'
import { liveAxis } from './live'

const snapshot: LiveSnapshot = {
    item: 'gaze',
    sides: [{ side: 'left', axes: [{ axis: 'x', filtered: 0.1, centered: 0.2, value: 0.3, clamped: 0.35, final: 0.4 }] }],
    job: null,
    jobResult: null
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
})
