import type { AxisOutput, LiveSnapshot } from '$lib/api/types'

/**
 * The live values of one axis, if the snapshot is for this item.
 *
 * @param live The newest snapshot, or null when nothing is watched.
 * @param item Item id.
 * @param side Side id.
 * @param axis Axis id.
 */
export function liveAxis(live: LiveSnapshot | null, item: string, side: string, axis: string): AxisOutput | undefined {
    if (live?.item !== item) return undefined

    return live.sides.find(s => s.side === side)?.axes.find(a => a.axis === axis)
}
