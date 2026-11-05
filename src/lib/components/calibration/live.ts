import type { AxisOutput, LiveSnapshot } from '$lib/api/types'

/**
 * The live values of one axis, if the snapshot is for this item and the axis has data. An axis without data holds
 * old or never-fed values, so nothing should show them as live.
 *
 * @param live The newest snapshot, or null when nothing is watched.
 * @param item Item id.
 * @param side Side id.
 * @param axis Axis id.
 */
export function liveAxis(live: LiveSnapshot | null, item: string, side: string, axis: string): AxisOutput | undefined {
    if (live?.item !== item) return undefined

    const output = live.sides.find(s => s.side === side)?.axes.find(a => a.axis === axis)

    return output?.active ? output : undefined
}

/**
 * The sides of an item with an axis that has no data.
 *
 * @param live The newest snapshot, or null when nothing is watched.
 * @param item Item id.
 * @returns Side ids; empty until a snapshot of this item has arrived, since nothing is known before that.
 */
export function sidesWithoutData(live: LiveSnapshot | null, item: string): string[] {
    if (live?.item !== item) return []

    return live.sides.filter(side => side.axes.some(axis => !axis.active)).map(side => side.side)
}
