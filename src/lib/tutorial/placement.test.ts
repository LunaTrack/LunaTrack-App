import { describe, expect, it } from 'vitest'
import { BUBBLE_GAP, CORNERS, cornerRect, fitsInCorner, overlaps, pickCorner, placeBubble, type Rect } from './placement'

const area: Rect = { left: 200, top: 36, right: 1400, bottom: 640 }
const size = { width: 300, height: 340 }

/** A rectangle from its place and size. */
const rect = (left: number, top: number, width: number, height: number): Rect => ({
    left,
    top,
    right: left + width,
    bottom: top + height
})

describe('pickCorner', () => {
    it('stays while nothing is covered, whichever corner it is in', () => {
        // A window that went aside must not jump back as soon as its old corner is free again.
        for (const corner of CORNERS) expect(pickCorner(corner, size, area, [rect(700, 300, 50, 30)])).toBe(corner)
    })

    it('leaves a corner that covers something for the first free one', () => {
        const button = rect(1300, 600, 60, 30)

        expect(pickCorner('bottom-right', size, area, [button])).toBe('top-right')

        // With the whole right side taken, it goes to the left.
        expect(pickCorner('bottom-right', size, area, [rect(1200, 36, 200, 604)])).toBe('bottom-left')
    })

    it('covers a dialog rather than what the step needs', () => {
        // The dialog fills the page, so every corner covers it, but only one covers its button.
        const dialog = rect(220, 50, 1160, 580)
        const save = rect(1300, 590, 60, 30)

        expect(pickCorner('bottom-right', size, area, [save], [dialog])).toBe('top-right')
        expect(pickCorner('top-right', size, area, [save], [dialog])).toBe('top-right')
    })

    it('stays when every corner covers something needed', () => {
        // Moving would gain nothing, and moving every frame would flicker.
        expect(pickCorner('top-left', size, area, [area])).toBe('top-left')
    })
})

describe('fitsInCorner', () => {
    it('is false only when every corner covers something', () => {
        // The window folds up then, so one free corner must be enough to keep it open.
        const dialog = rect(420, 60, 700, 560)

        expect(fitsInCorner(size, area, [dialog])).toBe(false)
        expect(fitsInCorner({ width: 140, height: 38 }, area, [dialog])).toBe(true)
        expect(fitsInCorner(size, area, [])).toBe(true)
    })
})

describe('placeBubble', () => {
    const windowArea = rect(0, 0, 1440, 810)
    const bubble = { width: 260, height: 120 }

    it('goes below a target with room, centred on it', () => {
        const place = placeBubble(rect(600, 100, 100, 40), bubble, windowArea)

        expect(place).toEqual({ side: 'bottom', left: 520, top: 140 + BUBBLE_GAP, arrow: 130 })
    })

    it('takes another side where there is no room below', () => {
        expect(placeBubble(rect(600, 760, 100, 40), bubble, windowArea).side).toBe('top')

        // A target as tall as the window leaves only the sides.
        expect(placeBubble(rect(100, 0, 100, 810), bubble, windowArea).side).toBe('right')
        expect(placeBubble(rect(1300, 0, 100, 810), bubble, windowArea).side).toBe('left')
    })

    it('stays inside the window and off its target, with the arrow still on the target', () => {
        // Targets of a toolbar button's size all over the window, the corners included.
        for (let left = 0; left <= 1404; left += 36) {
            for (let top = 0; top <= 774; top += 43) {
                const target = rect(left, top, 36, 36)
                const place = placeBubble(target, bubble, windowArea)
                const box = rect(place.left, place.top, bubble.width, bubble.height)

                expect(box.left).toBeGreaterThanOrEqual(0)
                expect(box.top).toBeGreaterThanOrEqual(0)
                expect(box.right).toBeLessThanOrEqual(1440)
                expect(box.bottom).toBeLessThanOrEqual(810)
                expect(overlaps(box, target)).toBe(false)

                // The arrow is on the bubble's edge and within the target's span.
                const beside = place.side === 'left' || place.side === 'right'
                const tip = beside ? box.top + place.arrow : box.left + place.arrow
                const [from, to] = beside ? [target.top, target.bottom] : [target.left, target.right]

                expect(tip).toBeGreaterThanOrEqual(from)
                expect(tip).toBeLessThanOrEqual(to)
            }
        }
    })

    it('still shows all of itself when no side has room', () => {
        // The target fills the window, as a dialog can; the bubble then lies over it.
        const place = placeBubble(windowArea, bubble, windowArea)

        expect(place.left).toBeGreaterThanOrEqual(0)
        expect(place.top).toBeGreaterThanOrEqual(0)
        expect(place.left + bubble.width).toBeLessThanOrEqual(1440)
        expect(place.top + bubble.height).toBeLessThanOrEqual(810)
    })
})

describe('cornerRect', () => {
    it('keeps the same distance from the edges in every corner', () => {
        expect(cornerRect('bottom-right', size, area)).toEqual({ left: 1084, top: 284, right: 1384, bottom: 624 })
        expect(cornerRect('top-left', size, area)).toEqual({ left: 216, top: 52, right: 516, bottom: 392 })
    })
})
