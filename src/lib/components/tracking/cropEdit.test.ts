import { describe, expect, it } from 'vitest'
import type { CameraCrop } from '$lib/api/types'
import {
    clampCrop,
    cropCorners,
    movedCrop,
    normalizeAngle,
    resizedCrop,
    hasWindowView,
    stageView,
    toFramePoint,
    turnedCrop,
    windowStyle
} from './cropEdit'

/** A crop with the given centre, size and turn. */
function crop(centerX: number, centerY: number, width: number, height: number, angleDeg = 0): CameraCrop {
    return { centerX, centerY, width, height, angleDeg }
}

/** The frame point `distance` pixels from the centre, straight up (-y) or to the right (+x). */
function above(c: CameraCrop, distance: number): { x: number; y: number } {
    return { x: c.centerX, y: c.centerY - distance }
}

describe('normalizeAngle', () => {
    // Property: every angle lands in (-180, 180] and keeps its direction.
    it('wraps angles into (-180, 180]', () => {
        expect(normalizeAngle(270)).toBe(-90)
        expect(normalizeAngle(-180)).toBe(180)
        expect(normalizeAngle(540)).toBe(180)
        expect(normalizeAngle(10)).toBe(10)
    })
})

describe('cropCorners', () => {
    // Property: the corners follow the turn, so a 100 x 50 crop turned 90 degrees is 50 wide and 100 tall on screen.
    it('turns the corners with the rectangle', () => {
        const corners = cropCorners(crop(112, 112, 100, 50, 90))

        expect(corners[0][0]).toBeCloseTo(137, 6)
        expect(corners[0][1]).toBeCloseTo(62, 6)
        expect(corners[2][0]).toBeCloseTo(87, 6)
        expect(corners[2][1]).toBeCloseTo(162, 6)
    })
})

describe('resizedCrop', () => {
    // Property: dragging the corner opposite a fixed one leaves that fixed corner where it was, even when turned.
    it('keeps the opposite corner in place when the bottom-right corner is dragged', () => {
        const start = crop(112, 112, 100, 50, 90)
        const before = cropCorners(start)
        const corner = cropCorners(start)[2]

        const after = cropCorners(resizedCrop(start, 1, 1, { x: corner[0] + 10, y: corner[1] + 4 }))

        expect(Math.abs(after[0][0] - before[0][0])).toBeLessThan(0.11)
        expect(Math.abs(after[0][1] - before[0][1])).toBeLessThan(0.11)
    })

    // Property: a drag of one edge changes only that side, so the height stays as it was.
    it('keeps the height when only the right edge is dragged', () => {
        const start = crop(112, 112, 100, 50)

        const after = resizedCrop(start, 1, 0, { x: 170, y: 112 })

        expect(after.height).toBe(50)
        expect(after.width).toBe(108)
    })

    // Property: a side never leaves the range the backend keeps, however far the pointer goes.
    it('clamps a side to the allowed range', () => {
        const start = crop(112, 112, 100, 50)

        expect(resizedCrop(start, 1, 0, { x: 112 - 50 + 2, y: 112 }).width).toBe(16)
        expect(resizedCrop(start, 1, 0, { x: 1000, y: 112 }).width).toBe(448)
    })
})

describe('movedCrop', () => {
    // Property: a move shifts the centre by the delta and keeps the size and turn.
    it('moves the centre and clamps it into the frame', () => {
        expect(movedCrop(crop(112, 112, 100, 50, 30), 5, -3)).toEqual(crop(117, 109, 100, 50, 30))
        expect(movedCrop(crop(10, 10, 100, 50), -50, 0).centerX).toBe(0)
    })
})

describe('turnedCrop', () => {
    // Property: the turn is measured from straight up, clockwise on screen.
    it('turns to point at the pointer', () => {
        const start = crop(112, 112, 100, 50)

        expect(turnedCrop(start, above(start, 40), false).angleDeg).toBe(0)
        expect(turnedCrop(start, { x: 152, y: 112 }, false).angleDeg).toBe(90)
        expect(turnedCrop(start, { x: 112, y: 152 }, false).angleDeg).toBe(180)
    })

    // Property: with snap on, the turn rounds to the nearest 15 degrees.
    it('snaps to 15 degree steps', () => {
        const start = crop(112, 112, 100, 50)
        const angle = (52 * Math.PI) / 180

        // A pointer 52 degrees clockwise from straight up
        const point = { x: 112 + 40 * Math.sin(angle), y: 112 - 40 * Math.cos(angle) }

        expect(turnedCrop(start, point, true).angleDeg).toBe(45)
        expect(turnedCrop(start, point, false).angleDeg).toBeCloseTo(52, 6)
    })
})

describe('toFramePoint', () => {
    // Property: a click at the middle of the element is the middle of the frame, whatever its size on screen.
    it('maps the element to the frame', () => {
        const rect = { left: 100, top: 50, width: 448, height: 448 } as DOMRect

        expect(toFramePoint(324, 274, rect)).toEqual({ x: 112, y: 112 })
    })
})

describe('clampCrop', () => {
    // Property: the centre stays in the frame, the sides in the range, and numbers keep one decimal place.
    it('clamps the centre and rounds to a tenth', () => {
        expect(clampCrop(crop(300, -5, 100.04, 50.06))).toEqual(crop(224, 0, 100, 50.1))
    })
})

describe('stageView', () => {
    // Property: Whole always shows the full sensor area of the scale.
    it('shows the whole area in Whole view', () => {
        expect(stageView('whole', { width: 640, height: 480 }, { x: 208, y: 128 })).toEqual({ x: 0, y: 0, w: 640, h: 480 })
    })

    // Property: Window in Zoom 2x is a 4:3 view centred on the window, with room round it.
    it('centres a 4:3 view on the window in Zoom 2x', () => {
        const view = stageView('window', { width: 640, height: 480 }, { x: 208, y: 128 })

        expect(view.h).toBe(256)
        expect(view.w).toBeCloseTo((256 * 4) / 3, 6)
        expect(view.x + view.w / 2).toBeCloseTo(208 + 112, 6)
        expect(view.y + view.h / 2).toBeCloseTo(128 + 112, 6)
    })

    // Property: in Wide the window view would be wider than the area, so the whole area is shown.
    it('falls back to the whole area in Wide', () => {
        expect(stageView('window', { width: 320, height: 240 }, { x: 48, y: 8 })).toEqual({ x: 0, y: 0, w: 320, h: 240 })
    })
})

describe('hasWindowView', () => {
    // Property: only Zoom 2x has a Window view smaller than its area; in Wide the window already fills most of it.
    it('has a Window view in Zoom 2x only', () => {
        expect(hasWindowView({ width: 640, height: 480 })).toBe(true)
        expect(hasWindowView({ width: 320, height: 240 })).toBe(false)
    })
})

describe('windowStyle', () => {
    // Property: the window's place and size are percentages of the stage, so it stays put as the stage resizes.
    it('gives the window as percentages of the stage', () => {
        const style = windowStyle({ x: 0, y: 0, w: 320, h: 240 }, { x: 48, y: 8 })

        expect(style.left).toBeCloseTo(15, 6)
        expect(style.top).toBeCloseTo((8 / 240) * 100, 6)
        expect(style.width).toBeCloseTo(70, 6)
        expect(style.height).toBeCloseTo((224 / 240) * 100, 6)
    })
})
