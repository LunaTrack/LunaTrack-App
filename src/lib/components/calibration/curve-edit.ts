import type { Domain, Point } from '$lib/api/types'
import { domainRange } from '$lib/state/calibration'

/** Smallest horizontal distance between two neighbouring points, so the curve stays a function of x. */
export const MIN_GAP = 0.01

/** Fewest points a curve can have: it needs both ends. */
export const MIN_POINTS = 2

function clamp(value: number, lo: number, hi: number): number {
    return Math.min(hi, Math.max(lo, value))
}

/**
 * The straight line through the whole domain.
 *
 * @param domain Value range of the axis.
 */
export function linearCurve(domain: Domain): Point[] {
    const [lo, hi] = domainRange(domain)

    return [
        { x: lo, y: lo },
        { x: hi, y: hi }
    ]
}

/**
 * Insert a point at its place in the x order.
 *
 * @param points Curve points, ordered by x; not modified.
 * @param point The new point.
 * @param domain Value range of the axis; the point is clamped into it.
 * @returns The new list, or the same list when another point is within {@link MIN_GAP} of the new x.
 */
export function insertPoint(points: Point[], point: Point, domain: Domain): Point[] {
    const [lo, hi] = domainRange(domain)
    const next = { x: clamp(point.x, lo, hi), y: clamp(point.y, lo, hi) }

    if (points.some(p => Math.abs(p.x - next.x) < MIN_GAP)) return points

    const index = points.findIndex(p => p.x > next.x)

    return index < 0 ? [...points, next] : [...points.slice(0, index), next, ...points.slice(index)]
}

/**
 * Insert a point in the middle of the widest horizontal gap.
 *
 * @param points Curve points, ordered by x; not modified.
 * @param yAt The current curve, giving the height at an x.
 * @param domain Value range of the axis.
 * @returns The new list, or the same list when no gap is wide enough for another point.
 */
export function insertAtWidestGap(points: Point[], yAt: (x: number) => number, domain: Domain): Point[] {
    let widest = -1
    let width = 0

    for (let i = 0; i + 1 < points.length; i++) {
        const gap = points[i + 1].x - points[i].x
        if (gap > width) {
            width = gap
            widest = i
        }
    }

    if (widest < 0 || width < 2 * MIN_GAP) return points

    const x = (points[widest].x + points[widest + 1].x) / 2

    return insertPoint(points, { x, y: yAt(x) }, domain)
}

/**
 * Remove a point, keeping at least {@link MIN_POINTS}.
 *
 * @param points Curve points; not modified.
 * @param index Point to remove.
 * @returns The new list, or the same list when the point is not removable.
 */
export function removePoint(points: Point[], index: number): Point[] {
    if (points.length <= MIN_POINTS || index < 0 || index >= points.length) return points

    return points.filter((_, i) => i !== index)
}

/**
 * Move a point, keeping it between its neighbours and inside the domain.
 *
 * @param points Curve points, ordered by x; not modified.
 * @param index Point to move.
 * @param to Wanted position.
 * @param domain Value range of the axis.
 * @returns The new list; ordered by x with every gap at least {@link MIN_GAP}.
 */
export function movePoint(points: Point[], index: number, to: Point, domain: Domain): Point[] {
    if (index < 0 || index >= points.length) return points

    const [lo, hi] = domainRange(domain)
    const left = index > 0 ? points[index - 1].x + MIN_GAP : lo
    const right = index < points.length - 1 ? points[index + 1].x - MIN_GAP : hi
    // A squeezed neighbourhood leaves no room; the point then stays where it is.
    const x = left > right ? points[index].x : clamp(to.x, left, right)

    return points.map((p, i) => (i === index ? { x, y: clamp(to.y, lo, hi) } : p))
}

/**
 * Move a point by a step, as the arrow keys do.
 *
 * @param points Curve points, ordered by x; not modified.
 * @param index Point to move.
 * @param dx Horizontal step.
 * @param dy Vertical step.
 * @param domain Value range of the axis.
 */
export function nudgePoint(points: Point[], index: number, dx: number, dy: number, domain: Domain): Point[] {
    const p = points[index]

    return p ? movePoint(points, index, { x: p.x + dx, y: p.y + dy }, domain) : points
}

/**
 * The height of a sampled curve at an x, by linear interpolation.
 *
 * @param samples Points ordered by x.
 * @param x Input value.
 * @returns The height; the nearest end's height outside the samples, 0 for no samples.
 */
export function interpolate(samples: Point[], x: number): number {
    if (samples.length === 0) return 0
    if (x <= samples[0].x) return samples[0].y

    for (let i = 1; i < samples.length; i++) {
        const a = samples[i - 1]
        const b = samples[i]

        if (x <= b.x) return b.x === a.x ? b.y : a.y + ((b.y - a.y) * (x - a.x)) / (b.x - a.x)
    }

    return samples[samples.length - 1].y
}
