/** A rectangle in window pixels; a DOMRect is one. */
export interface Rect {
    left: number
    top: number
    right: number
    bottom: number
}

export interface Size {
    width: number
    height: number
}

export type Corner = 'bottom-right' | 'top-right' | 'bottom-left' | 'top-left'

/** The corners in the order they are tried. The right ones come first, away from the lists on the left. */
export const CORNERS: readonly Corner[] = ['bottom-right', 'top-right', 'bottom-left', 'top-left']

/** Distance of the tutorial window from the edges of the page, in px; `--s-4`. */
export const CORNER_MARGIN = 16

/** Which side of its target a bubble is on. */
export type Side = 'bottom' | 'top' | 'right' | 'left'

/** The sides in the order they are tried. Below comes first, where the eye goes after reading the target. */
const SIDES: readonly Side[] = ['bottom', 'top', 'right', 'left']

/** Room between a bubble and its target, where the arrow is, in px. */
export const BUBBLE_GAP = 12

/** Closest a bubble comes to the edge of the window, in px. */
const EDGE = 8

/** Closest the arrow comes to a corner of its bubble, in px, past the rounding. */
const ARROW_INSET = 18

/** Where a bubble goes. */
export interface BubblePlace {
    side: Side
    left: number
    top: number
    /** Where the arrow is along the bubble's edge that faces the target, from its left or top, in px. */
    arrow: number
}

/** Whether two rectangles share any area; touching edges don't count. */
export function overlaps(a: Rect, b: Rect): boolean {
    return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/**
 * Where a window of `size` is in a corner of `area`.
 *
 * @param corner The corner.
 * @param size The window's size.
 * @param area What the corners belong to.
 */
export function cornerRect(corner: Corner, size: Size, area: Rect): Rect {
    const left = corner.endsWith('left') ? area.left + CORNER_MARGIN : area.right - CORNER_MARGIN - size.width
    const top = corner.startsWith('top') ? area.top + CORNER_MARGIN : area.bottom - CORNER_MARGIN - size.height

    return { left, top, right: left + size.width, bottom: top + size.height }
}

/**
 * Whether a window of `size` in this corner covers none of `rects`.
 *
 * @param corner The corner.
 * @param size The window's size.
 * @param area What the corners belong to.
 * @param rects What must stay uncovered.
 */
function isClear(corner: Corner, size: Size, area: Rect, rects: readonly Rect[]): boolean {
    const box = cornerRect(corner, size, area)

    return !rects.some(rect => overlaps(box, rect))
}

/** Whether a window of `size` fits in any corner of `area` without covering `rects`. */
export function fitsInCorner(size: Size, area: Rect, rects: readonly Rect[]): boolean {
    return CORNERS.some(corner => isClear(corner, size, area, rects))
}

/**
 * Choose the corner the tutorial window sits in. It stays where it is while it covers nothing, so it never moves back
 * and forth; otherwise it takes the first corner that is free.
 *
 * @param current The corner it is in.
 * @param size The window's size.
 * @param area What the corners belong to.
 * @param needed What the user needs for the step. Covering it is the last resort.
 * @param others What is better left uncovered, such as an open dialog.
 * @returns The corner: one that covers nothing, else one that covers nothing needed, else the current one.
 */
export function pickCorner(
    current: Corner,
    size: Size,
    area: Rect,
    needed: readonly Rect[],
    others: readonly Rect[] = []
): Corner {
    const candidates = [current, ...CORNERS.filter(corner => corner !== current)]

    return (
        candidates.find(corner => isClear(corner, size, area, [...needed, ...others])) ??
        candidates.find(corner => isClear(corner, size, area, needed)) ??
        current
    )
}

/**
 * Place a bubble beside its target, inside the window.
 *
 * @param target What the bubble points at.
 * @param size The bubble's size.
 * @param area The window.
 * @returns The place on the first side with room for all of it, else on the side with the most room, where it may
 * reach over the target.
 */
export function placeBubble(target: Rect, size: Size, area: Rect): BubblePlace {
    const room: Record<Side, number> = {
        bottom: area.bottom - EDGE - target.bottom - BUBBLE_GAP - size.height,
        top: target.top - BUBBLE_GAP - size.height - area.top - EDGE,
        right: area.right - EDGE - target.right - BUBBLE_GAP - size.width,
        left: target.left - BUBBLE_GAP - size.width - area.left - EDGE
    }
    const side =
        SIDES.find(candidate => room[candidate] >= 0) ?? SIDES.reduce((best, other) => (room[other] > room[best] ? other : best))

    const centreX = (target.left + target.right) / 2
    const centreY = (target.top + target.bottom) / 2
    const beside = side === 'right' || side === 'left'

    const wanted = {
        left: side === 'right' ? target.right + BUBBLE_GAP : target.left - BUBBLE_GAP - size.width,
        top: side === 'bottom' ? target.bottom + BUBBLE_GAP : target.top - BUBBLE_GAP - size.height
    }

    // Centred on the target along the shared edge, then pushed back inside the window
    const left = clamp(beside ? wanted.left : centreX - size.width / 2, area.left + EDGE, area.right - EDGE - size.width)
    const top = clamp(beside ? centreY - size.height / 2 : wanted.top, area.top + EDGE, area.bottom - EDGE - size.height)

    // The arrow keeps pointing at the target's centre when the bubble was pushed
    const arrow = beside
        ? clamp(centreY - top, ARROW_INSET, size.height - ARROW_INSET)
        : clamp(centreX - left, ARROW_INSET, size.width - ARROW_INSET)

    return { side, left, top, arrow }
}

/** Force a value between two bounds; the lower one wins when they cross. */
function clamp(value: number, min: number, max: number): number {
    return Math.max(min, Math.min(max, value))
}
