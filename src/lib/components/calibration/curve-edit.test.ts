import { describe, expect, it } from 'vitest'
import {
    insertAtWidestGap,
    insertPoint,
    interpolate,
    linearCurve,
    MIN_GAP,
    movePoint,
    nudgePoint,
    removePoint
} from './curve-edit'

const line = linearCurve('signed')

/** Whether the points are strictly ordered with gaps of at least MIN_GAP (up to float noise). */
function ordered(points: { x: number }[]): boolean {
    return points.every((p, i) => i === 0 || p.x - points[i - 1].x >= MIN_GAP - 1e-9)
}

describe('linearCurve', () => {
    // Property: the line spans exactly the domain, from corner to corner.
    it('goes through the domain corners', () => {
        expect(linearCurve('unit')).toEqual([
            { x: 0, y: 0 },
            { x: 1, y: 1 }
        ])
        expect(line[0]).toEqual({ x: -1, y: -1 })
    })
})

describe('insertPoint', () => {
    // Property: the result stays ordered by x, wherever the point lands.
    it('inserts in x order', () => {
        const next = insertPoint(line, { x: 0.2, y: 0.5 }, 'signed')

        expect(next.map(p => p.x)).toEqual([-1, 0.2, 1])
    })

    // Property: a point too close to an existing one is refused, so no zero-width segments appear.
    it('refuses a point within the minimum gap', () => {
        expect(insertPoint(line, { x: -0.995, y: 0 }, 'signed')).toBe(line)
    })

    // Property: the new point is inside the domain.
    it('clamps into the domain', () => {
        const next = insertPoint(line, { x: 0, y: 5 }, 'signed')

        expect(next[1].y).toBe(1)
    })
})

describe('insertAtWidestGap', () => {
    // Property: the point goes in the middle of the widest gap and takes its height from the curve.
    it('splits the widest gap at the curve height', () => {
        const points = [
            { x: 0, y: 0 },
            { x: 0.2, y: 0.2 },
            { x: 1, y: 1 }
        ]
        const next = insertAtWidestGap(points, x => x * 0.5, 'unit')

        expect(next).toHaveLength(4)
        expect(next[2]).toEqual({ x: 0.6, y: 0.3 })
    })

    // Property: nothing is inserted where no room is left.
    it('does nothing when every gap is too narrow', () => {
        const tight = [
            { x: 0, y: 0 },
            { x: 0.015, y: 0.1 }
        ]

        expect(insertAtWidestGap(tight, () => 0, 'unit')).toBe(tight)
    })
})

describe('removePoint', () => {
    // Property: a curve never drops below its two ends.
    it('keeps at least two points', () => {
        expect(removePoint(line, 0)).toBe(line)
    })

    // Property: only the chosen point disappears.
    it('removes the chosen point', () => {
        const three = insertPoint(line, { x: 0, y: 0 }, 'signed')

        expect(removePoint(three, 1)).toEqual(line)
    })
})

describe('movePoint', () => {
    const three = [
        { x: -1, y: -1 },
        { x: 0, y: 0 },
        { x: 1, y: 1 }
    ]

    // Property: dragging past a neighbour stops short of it, so the order never changes.
    it('stops at the neighbours', () => {
        const right = movePoint(three, 1, { x: 5, y: 0 }, 'signed')
        const left = movePoint(three, 1, { x: -5, y: 0 }, 'signed')

        expect(right[1].x).toBeCloseTo(1 - MIN_GAP)
        expect(left[1].x).toBeCloseTo(-1 + MIN_GAP)
        expect(ordered(right) && ordered(left)).toBe(true)
    })

    // Property: the y value stays inside the domain.
    it('clamps y into the domain', () => {
        expect(movePoint(three, 1, { x: 0, y: -9 }, 'signed')[1].y).toBe(-1)
    })

    // Property: the ends may move in x but never leave the domain.
    it('keeps the ends inside the domain', () => {
        const moved = movePoint(three, 0, { x: -9, y: 0 }, 'signed')

        expect(moved[0].x).toBe(-1)
    })

    // Property: the input is not modified, so the committed curve stays intact while dragging.
    it('does not mutate its input', () => {
        const copy = structuredClone(three)
        movePoint(three, 1, { x: 0.3, y: 0.3 }, 'signed')

        expect(three).toEqual(copy)
    })
})

describe('nudgePoint', () => {
    // Property: a nudge is a move by the step, under the same constraints.
    it('moves by the step and respects the limits', () => {
        const three = insertPoint(line, { x: 0, y: 0 }, 'signed')

        expect(nudgePoint(three, 1, 0.01, -0.01, 'signed')[1]).toEqual({ x: 0.01, y: -0.01 })
        expect(nudgePoint(three, 2, 0.5, 0.5, 'signed')[2]).toEqual({ x: 1, y: 1 })
    })
})

describe('interpolate', () => {
    const samples = [
        { x: 0, y: 0 },
        { x: 1, y: 2 }
    ]

    // Property: between samples the answer is on the straight segment; outside it is the nearest end.
    it('interpolates linearly and clamps at the ends', () => {
        expect(interpolate(samples, 0.5)).toBe(1)
        expect(interpolate(samples, -3)).toBe(0)
        expect(interpolate(samples, 3)).toBe(2)
        expect(interpolate([], 0.5)).toBe(0)
    })
})
