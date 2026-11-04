/** How far a splitter may move its pane. */
export interface SplitLimits {
    min: number
    max: number
    /** Dragging below this size collapses the pane instead of squeezing it to `min`. */
    collapseAt?: number
    /** Size of a collapsed pane; 0 by default. */
    collapsedSize?: number
}

/**
 * The size for a raw dragged size: below `collapseAt` it snaps to `collapsedSize`, otherwise it is clamped to
 * `min`..`max`. A raw size between `collapseAt` and `min` therefore gives `min`.
 *
 * @param raw The size the pointer or key asks for.
 * @param limits The bounds of the pane.
 */
export function resizeTo(raw: number, limits: SplitLimits): number {
    const { min, max, collapseAt, collapsedSize = 0 } = limits

    if (collapseAt !== undefined && raw < collapseAt) return collapsedSize

    return Math.min(max, Math.max(min, raw))
}
