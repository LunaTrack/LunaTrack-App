import type { AxisOutput, LiveSnapshot } from '$lib/api/types'
import type { NoDataReason } from '$lib/state/tracking'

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

/**
 * The axes of one side of the watched item that have no data.
 *
 * @param live The newest snapshot, or null when nothing is watched.
 * @param item Item id.
 * @param side Side id.
 * @returns Axis ids; empty until a snapshot of this item has arrived.
 */
export function inactiveAxes(live: LiveSnapshot | null, item: string, side: string): string[] {
    if (live?.item !== item) return []

    return (
        live.sides
            .find(s => s.side === side)
            ?.axes.filter(axis => !axis.active)
            .map(axis => axis.axis) ?? []
    )
}

/** One line of the no-data notes: a reason, for the whole item (`side` null) or for one side. */
export interface NoDataLine {
    /** Null when the tracking state does not say why. */
    reason: NoDataReason | null
    side: string | null
}

/**
 * The lines of the no-data notes. Sides that share a reason get one line for the whole item when they are all of
 * its sides; otherwise each side gets its own line.
 *
 * @param sides The sides without data, each with its reason.
 * @param sideCount How many sides the item has.
 */
export function noDataLines(sides: { side: string; reason: NoDataReason | null }[], sideCount: number): NoDataLine[] {
    const reasons = [...new Set(sides.map(entry => entry.reason))]

    return reasons.flatMap((reason): NoDataLine[] => {
        const group = sides.filter(entry => entry.reason === reason)

        if (group.length === sideCount) return [{ reason, side: null }]

        return group.map(entry => ({ reason, side: entry.side }))
    })
}
