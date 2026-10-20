import { describe, expect, it } from 'vitest'
import { moveHandle, nearestHandle, parseValue, snapValue } from './range-edit'

const bounds: [number, number] = [-1, 1]
const STEP = 0.005

describe('snapValue', () => {
    it('rounds to the grid and clamps to the bounds', () => {
        // The pointer gives arbitrary fractions, the calibration wants clean steps inside the domain.
        expect(snapValue(0.1234, bounds, STEP)).toBe(0.125)
        expect(snapValue(5, bounds, STEP)).toBe(1)
        expect(snapValue(-5, bounds, STEP)).toBe(-1)
    })
})

describe('moveHandle', () => {
    it('keeps the handles one step apart instead of crossing', () => {
        // Crossing handles would flip the range, so a handle stops at its neighbour.
        expect(moveHandle([-0.5, 0.5], 0, 0.9, bounds, STEP)).toEqual([0.495, 0.5])
        expect(moveHandle([-0.5, 0.5], 1, -0.9, bounds, STEP)).toEqual([-0.5, -0.495])
    })

    it('moves a free handle to the snapped value and leaves the other alone', () => {
        // Dragging one handle must never disturb its partner.
        expect(moveHandle([-0.5, 0.5], 1, 0.7012, bounds, STEP)).toEqual([-0.5, 0.7])
    })
})

describe('nearestHandle', () => {
    it('picks the closer handle and uses the pointer side for equal handles', () => {
        // A click on empty track moves the nearest handle; stacked handles must both stay reachable.
        expect(nearestHandle([-0.5, 0.5], -0.2)).toBe(0)
        expect(nearestHandle([-0.5, 0.5], 0.4)).toBe(1)
        expect(nearestHandle([0.2, 0.2], 0.1)).toBe(0)
        expect(nearestHandle([0.2, 0.2], 0.3)).toBe(1)
    })
})

describe('parseValue', () => {
    it('accepts decimals with a comma or a typographic minus and rejects text', () => {
        // The bubble field takes whatever the keyboard layout produces and ignores garbage.
        expect(parseValue(' 0,25 ')).toBe(0.25)
        expect(parseValue('−0.5')).toBe(-0.5)
        expect(parseValue('abc')).toBeNull()
        expect(parseValue('')).toBeNull()
    })
})
