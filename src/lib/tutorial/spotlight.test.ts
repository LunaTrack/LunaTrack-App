import { describe, expect, it } from 'vitest'
import {
    ARROW_ROOM,
    arrowBetween,
    dimPath,
    grow,
    intersection,
    mergeRects,
    overlaps,
    placeOnDark,
    placeWords,
    roomAround,
    type Point,
    type Rect
} from './spotlight'

const area: Rect = { left: 0, top: 36, right: 1400, bottom: 800 }
const size = { width: 360, height: 180 }

/** A rectangle from its place and size. */
const rect = (left: number, top: number, width: number, height: number): Rect => ({
    left,
    top,
    right: left + width,
    bottom: top + height
})

/** Where the words end up. */
const words = (target: Rect, lit: Rect[] = [], sizes = [size]) => placeWords(target, lit, sizes, area)

describe('overlaps', () => {
    it('counts shared area, not touching edges', () => {
        expect(overlaps(rect(0, 0, 10, 10), rect(9, 9, 10, 10))).toBe(true)
        expect(overlaps(rect(0, 0, 10, 10), rect(10, 0, 10, 10))).toBe(false)
    })
})

describe('placeWords', () => {
    it('goes below a target with room, in line with it', () => {
        expect(words(rect(600, 100, 100, 40))).toEqual(rect(470, 140 + ARROW_ROOM, 360, 180))
    })

    it('goes above or beside a target with no room below', () => {
        expect(words(rect(600, 750, 100, 40)).bottom).toBe(750 - ARROW_ROOM)

        // As tall as the window, so only the sides are left.
        expect(words(rect(100, 36, 100, 764)).left).toBe(200 + ARROW_ROOM)
    })

    it('goes above rather than beside a wide row at the bottom', () => {
        // Beside it the words would lie far from the switch in the row, over the navigation.
        const row = rect(496, 690, 742, 52)

        expect(words(row).bottom).toBe(690 - ARROW_ROOM)
    })

    it('leaves what else is lit uncovered, with a longer arrow', () => {
        // As in the crop window: the pictures stay visible while the slider beside them is used.
        const slider = rect(860, 300, 300, 92)
        const pictures = [rect(222, 85, 622, 468), rect(860, 40, 232, 232)]
        const place = words(slider, pictures)

        for (const lit of [slider, ...pictures]) expect(overlaps(place, lit)).toBe(false)
    })

    it('breaks the lines only when the wide words would cover something', () => {
        const narrow = { width: 240, height: 260 }

        expect(words(rect(600, 100, 100, 40), [], [size, narrow])).toEqual(rect(470, 140 + ARROW_ROOM, 360, 180))

        // A free strip of 300 px between two pictures, as wide as the narrow ones need.
        const strip = [rect(0, 200, 550, 600), rect(850, 200, 550, 600), rect(0, 36, 1400, 50)]
        const place = words(rect(680, 100, 40, 40), strip, [size, narrow])

        expect(place.right - place.left).toBe(240)
        for (const lit of strip) expect(overlaps(place, lit)).toBe(false)
    })

    it('comes closer to the target in a window with no place further away', () => {
        // The smallest window with large text: neither above nor below is there room for the whole arrow.
        const low: Rect = { left: 0, top: 36, right: 1400, bottom: 530 }
        const row = rect(495, 256, 860, 68)
        const place = placeWords(row, [], [{ width: 760, height: 120 }], low)

        expect(row.top - place.bottom).toBe(64)
        expect(arrowBetween(place, row)).not.toBeNull()
    })

    it('squeezes in beside what is lit rather than lying on it', () => {
        // The crop window at Save, in a window with little room between the buttons under the picture and Save.
        const save = rect(928, 595, 74, 54)
        const lit = [rect(38, 66, 516, 390), rect(38, 456, 516, 138), rect(568, 66, 430, 320)]
        const place = placeWords(save, lit, [{ width: 306, height: 160 }], { left: 0, top: 36, right: 1030, bottom: 696 })

        for (const each of [save, ...lit]) expect(overlaps(place, each)).toBe(false)
        expect(arrowBetween(place, save)).not.toBeNull()
    })

    it('lights less of the page only where the words would lie on it otherwise', () => {
        // The LED row of the crop window, with the stage on its left and the pictures above it, in a high and a low window.
        const led = rect(739, 280, 436, 101)
        const stage = rect(219, 0, 508, 345)
        const pictures = rect(743, 0, 428, 280)
        const choices = [[stage, pictures], [pictures]] as const
        const at = (bottom: number) => placeOnDark(led, choices, [{ width: 562, height: 183 }], { ...area, top: 0, bottom })

        expect(at(700).lit).toBe(choices[0])
        expect(at(549).lit).toBe(choices[1])
        for (const each of [led, pictures]) expect(overlaps(at(549).words, each)).toBe(false)
    })

    it('leaves everything lit where less of it would not help either', () => {
        const choices = [[area], [rect(0, 36, 1400, 700)]] as const

        expect(placeOnDark(rect(650, 700, 100, 40), choices, [size], area).lit).toBe(choices[0])
    })

    it('stays inside the window and off its target wherever that is', () => {
        for (let left = 0; left <= 1364; left += 44) {
            for (let top = 36; top <= 764; top += 52) {
                const target = rect(left, top, 36, 36)
                const place = words(target)

                expect(intersection(place, area)).toEqual(place)
                expect(overlaps(place, grow(target, ARROW_ROOM - 1))).toBe(false)
            }
        }
    })

    it('covers other lit places rather than the target when nothing is free', () => {
        const target = rect(650, 700, 100, 40)
        const place = words(target, [area])

        expect(overlaps(place, target)).toBe(false)
        expect(intersection(place, area)).toEqual(place)
    })
})

describe('arrowBetween', () => {
    /** Where the arrow starts and ends. */
    const ends = (from: Rect, to: Rect): [Point, Point] => {
        const numbers = arrowBetween(from, to)!.line.match(/-?\d+/g)!.map(Number)

        return [
            { x: numbers[0], y: numbers[1] },
            { x: numbers[6], y: numbers[7] }
        ]
    }

    it('ends just outside the target, on the side of the words', () => {
        const target = rect(600, 300, 100, 40)

        // Below, above, right and left of it.
        expect(ends(rect(470, 440, 360, 180), target)[1]).toEqual({ x: 650, y: 350 })
        expect(ends(rect(470, 50, 360, 180), target)[1]).toEqual({ x: 650, y: 290 })
        expect(ends(rect(800, 230, 360, 180), target)[1]).toEqual({ x: 710, y: 320 })
        expect(ends(rect(100, 230, 360, 180), target)[1]).toEqual({ x: 590, y: 320 })
    })

    it('leaves the side of words that are out of line, and turns towards the target', () => {
        const [start, end] = ends(rect(800, 500, 360, 180), rect(200, 100, 100, 40))

        expect(start.x).toBeLessThan(800)
        expect(start.y).toBeGreaterThan(500)
        expect(end).toEqual({ x: 250, y: 150 })
    })

    it('never touches the words or the target, wherever they are', () => {
        for (let left = 24; left <= 1016; left += 62) {
            for (let top = 60; top <= 596; top += 67) {
                const place = rect(left, top, 360, 180)
                const target = rect(650, 380, 60, 40)
                if (overlaps(place, grow(target, ARROW_ROOM - 1))) continue

                const [start, end] = ends(place, target)

                expect(overlaps(grow(place, 9), { left: start.x, top: start.y, right: start.x + 1, bottom: start.y + 1 })).toBe(
                    false
                )
                expect(overlaps(grow(target, 9), { left: end.x, top: end.y, right: end.x + 1, bottom: end.y + 1 })).toBe(false)
            }
        }
    })

    it('ends at the near part of a long target', () => {
        // The middle of a wide form would drag the arrow across it.
        expect(ends(rect(100, 300, 360, 180), rect(100, 100, 1200, 60))[1].x).toBe(280)
    })

    it('is left out when the words lie over the target or right beside it', () => {
        expect(arrowBetween(rect(100, 100, 300, 100), rect(100, 220, 300, 40))).toBeNull()
        expect(arrowBetween(rect(100, 100, 360, 180), rect(200, 150, 40, 40))).toBeNull()
    })
})

describe('roomAround', () => {
    const place = rect(400, 400, 300, 100)

    it('reaches as far as it may where nothing is lit', () => {
        expect(roomAround(place, [], 80)).toEqual({ left: 80, top: 80, right: 80, bottom: 80 })
        expect(roomAround(place, [rect(0, 0, 50, 50)], 80)).toEqual({ left: 80, top: 80, right: 80, bottom: 80 })
    })

    it('stops at what is lit, on that side only', () => {
        // Beside, above, and one off the corner, which only has to be avoided in one direction.
        expect(roomAround(place, [rect(730, 300, 100, 300)], 80)).toEqual({ left: 80, top: 80, right: 30, bottom: 80 })
        expect(roomAround(place, [rect(300, 200, 600, 160)], 80)).toEqual({ left: 80, top: 40, right: 80, bottom: 80 })
        expect(roomAround(place, [rect(350, 520, 40, 40)], 80)).toEqual({ left: 80, top: 80, right: 80, bottom: 20 })
    })

    it('leaves out what the words lie on', () => {
        expect(roomAround(place, [rect(500, 350, 50, 100)], 80)).toEqual({ left: 80, top: 80, right: 80, bottom: 80 })
    })
})

describe('mergeRects', () => {
    it('joins what overlaps, also through a third one', () => {
        const left = rect(0, 0, 100, 100)
        const right = rect(150, 0, 100, 100)

        expect(mergeRects([left, right])).toEqual([left, right])
        expect(mergeRects([left, right, rect(90, 20, 70, 20)])).toEqual([rect(0, 0, 250, 100)])
    })
})

describe('dimPath', () => {
    it('has one outline for the area and one for each hole', () => {
        const path = dimPath(area, [rect(100, 100, 50, 50), rect(300, 100, 8, 8)])

        expect(path.match(/M/g)).toHaveLength(3)
        expect(path.startsWith('M0 36H1400V800H0Z')).toBe(true)

        // A hole smaller than the rounding is still closed and has no negative sides.
        expect(path).toContain('M304 100H304')
    })
})
