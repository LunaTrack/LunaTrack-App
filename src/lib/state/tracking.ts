import type { AxisAvailability, ModelKind, TrackingSlot, TrackingState } from '../api/types'

/** Why an inactive axis gets no data, as the calibration pages word it. */
export type NoDataReason = 'notProvided' | 'noModel' | 'notRunning' | 'paused' | 'camera'

/**
 * The availability of one axis of one side of an item.
 *
 * @param state The tracking state, or null before it is loaded.
 * @param item Calibration item id.
 * @param side Side id.
 * @param axis Axis id.
 * @returns The availability, or null when the state does not know the axis.
 */
export function availabilityOf(state: TrackingState | null, item: string, side: string, axis: string): AxisAvailability | null {
    const row = state?.axes.find(candidate => candidate.item === item && candidate.side === side && candidate.axis === axis)

    return row?.availability ?? null
}

/**
 * Why the given inactive axes of one side get no data. Several reasons at once are answered by the one that is
 * most useful to act on: no model, then a model that is not running, then paused tracking or a silent camera, and only
 * then an axis no model gives. A camera outranks "not provided" because something the model does give is missing.
 *
 * @param state The tracking state, or null before it is loaded.
 * @param item Calibration item id.
 * @param side Side id.
 * @param axes Ids of the inactive axes of the side.
 * @returns The reason, or null when there is no state or no axis to explain.
 */
export function noDataReason(state: TrackingState | null, item: string, side: string, axes: string[]): NoDataReason | null {
    if (!state) return null

    const availabilities = axes
        .map(axis => availabilityOf(state, item, side, axis))
        .filter((availability): availability is AxisAvailability => availability !== null)

    if (availabilities.length === 0) return null
    if (availabilities.some(availability => availability === 'noModel')) return 'noModel'
    if (availabilities.some(availability => availability === 'notRunning')) return 'notRunning'
    if (availabilities.some(availability => availability === 'provided')) return state.paused ? 'paused' : 'camera'

    return 'notProvided'
}

/**
 * Whether a calibration item has any axis that a model can give. An item whose rows are all `notProvided` is not
 * provided by the current models at all.
 *
 * @param state The tracking state, or null before it is loaded; nothing is known then, so the item counts as provided.
 * @param item Calibration item id.
 */
export function itemProvided(state: TrackingState | null, item: string): boolean {
    if (!state) return true

    const rows = state.axes.filter(row => row.item === item)

    return rows.length === 0 || rows.some(row => row.availability !== 'notProvided')
}

/**
 * The model kinds a slot takes.
 *
 * @param slot The tracker slot.
 */
export function kindsOfSlot(slot: TrackingSlot): ModelKind[] {
    return slot === 'eye' ? ['etvrLeap', 'etvrNext'] : ['babbleFace']
}

/**
 * The slot a model kind feeds.
 *
 * @param kind The model kind.
 */
export function slotOfKind(kind: ModelKind): TrackingSlot {
    return kind === 'babbleFace' ? 'face' : 'eye'
}
