import type { Domain } from '$lib/api/types'
import { domainRange } from '$lib/state/calibration'

/** A lower and an upper handle value. */
export type Range = [number, number]

/**
 * Round a value to the step grid of the bar and keep it inside the bounds.
 *
 * @param value Any number.
 * @param bounds Lowest and highest value of the bar.
 * @param step Grid distance.
 */
export function snapValue(value: number, [min, max]: Range, step: number): number {
    const snapped = Math.round((value - min) / step) * step + min

    // toFixed removes the float residue of the multiplication (0.1 * 3).
    return Number(Math.min(max, Math.max(min, snapped)).toFixed(6))
}

/**
 * Move one handle to a value. The handles never cross: the lower one stays at least one step below the upper one.
 *
 * @param range The current handles.
 * @param index Which handle moves: 0 lower, 1 upper.
 * @param value Where it should go; snapped and limited here.
 * @param bounds Lowest and highest value of the bar.
 * @param step Grid distance, also the smallest gap between the handles.
 */
export function moveHandle(range: Range, index: 0 | 1, value: number, bounds: Range, step: number): Range {
    const snapped = snapValue(value, bounds, step)

    if (index === 0) return [Math.min(snapped, Math.max(bounds[0], range[1] - step)), range[1]]

    return [range[0], Math.max(snapped, Math.min(bounds[1], range[0] + step))]
}

/**
 * The handle closest to a value. On a tie (equal handles, or exactly in the middle) the side of the pointer decides.
 *
 * @param range The handles.
 * @param value The pointer value.
 */
export function nearestHandle(range: Range, value: number): 0 | 1 {
    const low = Math.abs(value - range[0])
    const high = Math.abs(value - range[1])

    if (low !== high) return low < high ? 0 : 1

    return value < range[0] ? 0 : 1
}

/**
 * Turn typed text into a handle value, or null when it is not a number.
 *
 * @param text What the user typed; a decimal comma is accepted, and a typographic minus.
 */
export function parseValue(text: string): number | null {
    const clean = text.trim().replace(',', '.').replace('−', '-')
    if (clean === '') return null

    const parsed = Number(clean)

    return Number.isFinite(parsed) ? parsed : null
}

/**
 * Turn the two typed ends of a range into a range, as the range chip does.
 *
 * @param texts What the user typed for the lower and the upper end.
 * @param fallback The range before editing; an end that is not a number keeps its old value.
 * @param domain Value range of the axis; both ends are clamped into it.
 * @returns The ends in order; the backend still applies its own rules (such as 0 inside a signed range).
 */
export function parseRange(texts: [string, string], fallback: Range, domain: Domain): Range {
    const [min, max] = domainRange(domain)
    const [a, b] = texts.map((text, i) => Math.min(max, Math.max(min, parseValue(text) ?? fallback[i])))

    return a <= b ? [a, b] : [b, a]
}
