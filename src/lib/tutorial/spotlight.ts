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

/** A point in window pixels. */
export interface Point {
    x: number
    y: number
}

/** Rounding of what stays lit, in px. */
export const LIT_RADIUS = 10

/** Shortest way between the words and their target, in px: room for the arrow. */
export const ARROW_ROOM = 90

/** The same for a window without a place that far from the target: a short arrow is better than covered words. */
const LESS_ARROW_ROOM = [64, 42]

/** Room between the words and anything else that is lit, in px. */
const LIT_GAP = 28

/** The same where nothing is free with that much: close beside what is lit is better than on it. */
const LESS_LIT_GAP = 12

/** Closest the words come to the edge of the window, in px. */
const EDGE = 24

/** What narrower lines cost, in px of distance; wide ones read faster. */
const NARROW_COST = 60

/** Targets wider than this are pointed at where the words are, smaller ones at their middle, in px. */
const WIDE = 160

/** Room between the arrow and the line around the target, and between the arrow and the words, in px. */
const TIP_GAP = 10
const WORDS_GAP = 10

/** Longest way whose length still makes the arrow swing out further, in px. */
const LONGEST_SWING = 110

/** Least way the arrow needs in each direction to turn a corner, in px. */
const TURN = 30

/** Shortest way that still has an arrow, in px; on a shorter one there would only be its head. */
const LEAST_WAY = 36

/** Length and half of the width of the arrow's head, in px. */
const HEAD_LENGTH = 15
const HEAD_HALF = 14

/** Whether two rectangles share any area; touching edges don't count. */
export function overlaps(a: Rect, b: Rect): boolean {
    return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/** A rectangle that reaches further on every side, or less far with a negative value. */
export function grow(rect: Rect, by: number): Rect {
    return { left: rect.left - by, top: rect.top - by, right: rect.right + by, bottom: rect.bottom + by }
}

/** What two rectangles share; null when they share no area. */
export function intersection(a: Rect, b: Rect): Rect | null {
    if (!overlaps(a, b)) return null

    return {
        left: Math.max(a.left, b.left),
        top: Math.max(a.top, b.top),
        right: Math.min(a.right, b.right),
        bottom: Math.min(a.bottom, b.bottom)
    }
}

/**
 * Join the rectangles that overlap into one around both, until none do. A place that is cut out twice would be filled
 * again.
 */
export function mergeRects(rects: readonly Rect[]): Rect[] {
    const merged: Rect[] = []

    for (const rect of rects) {
        let joined = rect

        for (let index = 0; index < merged.length; index++) {
            if (!overlaps(merged[index], joined)) continue

            const [other] = merged.splice(index, 1)

            joined = {
                left: Math.min(other.left, joined.left),
                top: Math.min(other.top, joined.top),
                right: Math.max(other.right, joined.right),
                bottom: Math.max(other.bottom, joined.bottom)
            }

            // Bigger now, so it may reach one that was passed already
            index = -1
        }

        merged.push(joined)
    }

    return merged
}

/**
 * The outline of everything but the lit places, for an SVG path filled with the even-odd rule. The pointer goes through
 * the holes as well, since only what is filled takes it.
 *
 * @param area What is darkened.
 * @param lit The places to leave out; they must not overlap.
 */
export function dimPath(area: Rect, lit: readonly Rect[]): string {
    const outer = `M${area.left} ${area.top}H${area.right}V${area.bottom}H${area.left}Z`

    return outer + lit.map(roundedRect).join('')
}

function roundedRect({ left, top, right, bottom }: Rect): string {
    const r = Math.min(LIT_RADIUS, (right - left) / 2, (bottom - top) / 2)
    const corner = (x: number, y: number) => `A${r} ${r} 0 0 1 ${x} ${y}`

    return [
        `M${left + r} ${top}`,
        `H${right - r}${corner(right, top + r)}`,
        `V${bottom - r}${corner(right - r, bottom)}`,
        `H${left + r}${corner(left, bottom - r)}`,
        `V${top + r}${corner(left + r, top)}Z`
    ].join('')
}

/** How far two rectangles are apart in each direction; not above 0 where they face each other. */
function gaps(a: Rect, b: Rect): Point {
    return { x: Math.max(a.left - b.right, b.left - a.right), y: Math.max(a.top - b.bottom, b.top - a.bottom) }
}

/**
 * Place the words of an instruction: near their target, but off the target and everything else that is lit, however long
 * that makes the arrow.
 *
 * @param target What the words are about.
 * @param lit What else the user needs to see.
 * @param sizes How large the words are at each width they may have, the best one first.
 * @param area Where they may be.
 * @returns Where the words go. Without a free place it is where they cover least, and the target last of all.
 */
export function placeWords(target: Rect, lit: readonly Rect[], sizes: readonly Size[], area: Rect): Rect {
    let place = { words: target, covers: true }

    for (const litGap of [LIT_GAP, LESS_LIT_GAP]) {
        for (const arrowRoom of [ARROW_ROOM, ...LESS_ARROW_ROOM]) {
            place = bestPlace(target, lit, sizes, area, arrowRoom, litGap)

            if (!place.covers) return place.words
        }
    }

    // The last one, which kept the least away, so it covers no more than it has to
    return place.words
}

/**
 * Place the words where they lie on nothing lit, with less of the page lit if that is what it takes.
 *
 * @param target What the arrow points at.
 * @param choices What else may be lit, the most first. The first is what it comes to where none of them leaves a place.
 * @param sizes How large the words are at each width, the widest first.
 * @param area The part of the window they may use.
 */
export function placeOnDark(
    target: Rect,
    choices: readonly [readonly Rect[], ...(readonly Rect[])[]],
    sizes: readonly Size[],
    area: Rect
): { words: Rect; lit: readonly Rect[] } {
    const places = choices.map(lit => ({ words: placeWords(target, lit, sizes, area), lit }))

    return places.find(({ words, lit }) => ![target, ...lit].some(rect => overlaps(words, rect))) ?? places[0]
}

/** The best place with this much room for the arrow and beside what is lit, and whether the words cover something there. */
function bestPlace(target: Rect, lit: readonly Rect[], sizes: readonly Size[], area: Rect, arrowRoom: number, litGap: number) {
    const around = grow(target, arrowRoom)
    const others = lit.map(rect => grow(rect, litGap))

    let best = { words: target, covers: true }
    let bestCost = Infinity

    sizes.forEach((size, index) => {
        const maxLeft = area.right - EDGE - size.width
        const maxTop = area.bottom - EDGE - size.height

        // The best place touches something: it is in line with the target, or right beside what it must not cover
        const lefts = [
            (target.left + target.right - size.width) / 2,
            ...[around, ...others].flatMap(rect => [rect.left - size.width, rect.right]),
            area.left + EDGE,
            maxLeft
        ].map(left => clamp(left, area.left + EDGE, maxLeft))

        const tops = [
            (target.top + target.bottom - size.height) / 2,
            ...[around, ...others].flatMap(rect => [rect.top - size.height, rect.bottom]),
            area.top + EDGE,
            maxTop
        ].map(top => clamp(top, area.top + EDGE, maxTop))

        for (const top of tops) {
            for (const left of lefts) {
                const words = { left, top, right: left + size.width, bottom: top + size.height }

                // Covering counts by its area, which outweighs any distance
                const covered = 1000 * shared(words, around) + 100 * others.reduce((sum, rect) => sum + shared(words, rect), 0)
                const cost = covered + reach(words, target) + NARROW_COST * index

                if (cost < bestCost) {
                    best = { words, covers: covered > 0 }
                    bestCost = cost
                }
            }
        }
    })

    return best
}

/**
 * How far something soft around the words may reach on each side without touching what is lit, in px.
 *
 * @param words Where the words are.
 * @param lit The lit places. One that the words lie on themselves is left out, since nothing can stay off it.
 * @param most How far to reach where nothing is in the way.
 */
export function roomAround(words: Rect, lit: readonly Rect[], most: number): Rect {
    const room = { left: most, top: most, right: most, bottom: most }

    for (const rect of lit) {
        const { x, y } = gaps(words, rect)

        // Off it in one direction is enough, so the one that leaves more room
        if (Math.max(x, y) < 0) continue

        if (x >= y) {
            const side = rect.right <= words.left ? 'left' : 'right'
            room[side] = Math.min(room[side], x)
        } else {
            const side = rect.bottom <= words.top ? 'top' : 'bottom'
            room[side] = Math.min(room[side], y)
        }
    }

    return room
}

/** The area two rectangles share, in px². */
function shared(a: Rect, b: Rect): number {
    const both = intersection(a, b)

    return both === null ? 0 : (both.right - both.left) * (both.bottom - both.top)
}

/**
 * How long the arrow gets, and a little for words that are out of line, or above or beside instead of below, where the
 * eye goes next.
 */
function reach(words: Rect, target: Rect): number {
    const gap = gaps(words, target)
    const distance = Math.hypot(Math.max(gap.x, 0), Math.max(gap.y, 0))

    const offX = Math.abs(words.left + words.right - target.left - target.right) / 2
    const offY = Math.abs(words.top + words.bottom - target.top - target.bottom) / 2
    const outOfLine = 0.1 * (gap.y >= gap.x ? offX : offY)

    const side = words.top >= target.bottom ? 0 : words.bottom <= target.top ? 5 : 10

    return distance + outOfLine + side
}

/** The arrow from the words to their target, as two SVG paths. */
export interface Arrow {
    line: string
    head: string
}

/**
 * Draw the arrow as one curve, as if by hand.
 *
 * @param words Where the words are.
 * @param target What they are about.
 * @returns The arrow, or null when the words lie over their target or too close to it.
 */
export function arrowBetween(words: Rect, target: Rect): Arrow | null {
    const gap = gaps(words, target)

    if (Math.max(gap.x, gap.y) < LEAST_WAY) return null

    // Which way the arrow points in each direction
    const across = words.left + words.right < target.left + target.right ? 1 : -1
    const down = words.top + words.bottom < target.top + target.bottom ? 1 : -1

    const middle = {
        x: aim(words.left, words.right, target.left, target.right),
        y: aim(words.top, words.bottom, target.top, target.bottom)
    }

    // Where it leaves the words at their side, and where it reaches the target from above or below
    const side = across > 0 ? words.right + WORDS_GAP : words.left - WORDS_GAP
    const upright = { x: middle.x, y: down > 0 ? target.top - TIP_GAP : target.bottom + TIP_GAP }

    // Out of line both ways: out of the side of the words, then up or down to the target
    if (gap.x > 0 && gap.y > 0) {
        const start = { x: side, y: down > 0 ? words.bottom - TURN : words.top + TURN }
        const way = { x: Math.abs(upright.x - start.x), y: Math.abs(upright.y - start.y) }

        if (way.x >= TURN && way.y >= TURN) {
            const out = { x: start.x + across * way.x * 0.6, y: start.y }
            const back = { x: upright.x, y: upright.y - down * way.y * 0.6 }

            return arrow(start, out, back, upright)
        }
    }

    // Above or below the target
    if (gap.y >= gap.x) {
        const from = down > 0 ? words.bottom + WORDS_GAP : words.top - WORDS_GAP
        const { start, out, back } = bow(upright.x, upright.y, from, words.left, words.right)

        return arrow({ x: start.along, y: start.away }, { x: out.along, y: out.away }, { x: back.along, y: back.away }, upright)
    }

    // Beside it, which is the same turned by a right angle
    const level = { x: across > 0 ? target.left - TIP_GAP : target.right + TIP_GAP, y: middle.y }
    const { start, out, back } = bow(level.y, level.x, side, words.top, words.bottom)

    return arrow({ x: start.away, y: start.along }, { x: out.away, y: out.along }, { x: back.away, y: back.along }, level)
}

/**
 * Bend the way from the words to a target in line with them. It starts a bit to the side where the words have more room,
 * swings out to the other side and comes back to the target.
 *
 * @param end Where it ends along the side of the words.
 * @param tip Where it ends away from them.
 * @param from Where it starts away from them.
 * @param first Where the side of the words starts.
 * @param last Where it ends.
 */
function bow(end: number, tip: number, from: number, first: number, last: number) {
    const room = end * 2 <= first + last ? 1 : -1
    const way = tip - from
    const swing = room * Math.min(Math.abs(way), LONGEST_SWING)

    const along = clamp(end + swing * 0.32, first + TURN / 2, last - TURN / 2)

    return {
        start: { along, away: from },
        out: { along: along - swing * 0.5, away: from + way * 0.27 },
        back: { along: end - swing * 0.27, away: tip - way * 0.36 }
    }
}

/** A curve through two control points, with a head that points the way it ends. */
function arrow(start: Point, out: Point, back: Point, end: Point): Arrow {
    const length = Math.hypot(end.x - back.x, end.y - back.y)
    const ahead = { x: (end.x - back.x) / length, y: (end.y - back.y) / length }

    // Both ends of the head lie behind the tip, one on each side of the line
    const wing = (side: number) => ({
        x: end.x - ahead.x * HEAD_LENGTH - ahead.y * HEAD_HALF * side,
        y: end.y - ahead.y * HEAD_LENGTH + ahead.x * HEAD_HALF * side
    })

    return {
        line: `M${point(start)} C${point(out)} ${point(back)} ${point(end)}`,
        head: `M${point(wing(1))} L${point(end)} L${point(wing(-1))}`
    }
}

function point({ x, y }: Point): string {
    return `${Math.round(x)} ${Math.round(y)}`
}

/** Where along a side of the target the arrow ends: its middle, or on a long side the point nearest the words' middle. */
function aim(wordsFrom: number, wordsTo: number, from: number, to: number): number {
    const middle = (from + to) / 2

    return to - from <= WIDE ? middle : clamp((wordsFrom + wordsTo) / 2, from + WIDE / 4, to - WIDE / 4)
}

/** Force a value between two bounds; the lower one wins when they cross. */
function clamp(value: number, min: number, max: number): number {
    return Math.max(min, Math.min(max, value))
}
