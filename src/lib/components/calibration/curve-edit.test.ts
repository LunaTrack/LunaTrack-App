import { describe, expect, it } from 'vitest'
import {
    insertAtWidestGap,
    insertPoint,
    insertSymmetric,
    insertSymmetricAtWidestGap,
    interpolate,
    linearCurve,
    MIN_GAP,
    movePoint,
    moveSymmetric,
    nudgePoint,
    removePoint,
    removeSymmetric,
    symmetrize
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

/** Whether a curve is odd: every point has its mirror through the origin. */
function odd(points: { x: number; y: number }[]): boolean {
    return points.every(p => points.some(q => Math.abs(q.x + p.x) < 1e-9 && Math.abs(q.y + p.y) < 1e-9))
}

const sym = symmetrize([
    { x: -1, y: -1 },
    { x: 0.5, y: 0.3 },
    { x: 1, y: 1 }
])

describe('symmetrize', () => {
    // Property: the kept half survives, the other half is its mirror, and the origin is in the middle.
    it('mirrors the chosen half through the origin', () => {
        expect(sym).toEqual([
            { x: -1, y: -1 },
            { x: -0.5, y: -0.3 },
            { x: 0, y: 0 },
            { x: 0.5, y: 0.3 },
            { x: 1, y: 1 }
        ])

        const fromLeft = symmetrize(
            [
                { x: -1, y: -0.6 },
                { x: 1, y: 1 }
            ],
            'left'
        )
        expect(fromLeft.at(-1)).toEqual({ x: 1, y: 0.6 })
    })

    // Property: a symmetric curve is unchanged by another pass.
    it('is idempotent', () => {
        expect(symmetrize(sym)).toEqual(sym)
    })
})

describe('symmetric edits', () => {
    // Property: moving a point moves its mirror, and the result stays odd and ordered.
    it('moves the mirror point along', () => {
        const next = moveSymmetric(sym, 3, { x: 0.6, y: 0.1 }, 'signed')

        expect(next[1]).toEqual({ x: -0.6, y: -0.1 })
        expect(odd(next) && ordered(next)).toBe(true)
    })

    // Property: the origin of a symmetric curve cannot be moved or removed.
    it('keeps the origin fixed', () => {
        expect(moveSymmetric(sym, 2, { x: 0.2, y: 0.4 }, 'signed')).toBe(sym)
        expect(removeSymmetric(sym, 2)).toBe(sym)
    })

    // Property: adding and removing work on both halves at once, and each half keeps a point.
    it('adds and removes in pairs', () => {
        const added = insertSymmetric(sym, { x: -0.2, y: -0.4 }, 'signed')
        expect(added).toHaveLength(7)
        expect(odd(added)).toBe(true)

        const removed = removeSymmetric(added, 1)
        expect(removed).toHaveLength(5)
        expect(odd(removed)).toBe(true)

        const minimal = symmetrize(linearCurve('signed'))
        expect(removeSymmetric(minimal, 0)).toBe(minimal)
    })

    // Property: the widest gap is filled on the right and mirrored on the left.
    it('fills the widest gap on both sides', () => {
        const next = insertSymmetricAtWidestGap(sym, x => x, 'signed')

        expect(next).toHaveLength(7)
        expect(odd(next) && ordered(next)).toBe(true)
    })
})
