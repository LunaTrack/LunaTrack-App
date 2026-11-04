import { describe, expect, it } from 'vitest'
import { clampTo, parseNumber, scaledParser, snapTyped } from './numeric'

describe('parseNumber', () => {
    it('reads plain numbers, with a point or a comma', () => {
        expect(parseNumber('12')).toBe(12)
        expect(parseNumber(' -0.5 ')).toBe(-0.5)
        expect(parseNumber('1,5')).toBe(1.5)
    })

    it('rejects empty and non-numeric text', () => {
        expect(parseNumber('')).toBeNull()
        expect(parseNumber('   ')).toBeNull()
        expect(parseNumber('abc')).toBeNull()
        expect(parseNumber('1.5x')).toBeNull()
        expect(parseNumber('Infinity')).toBeNull()
    })
})

describe('clampTo', () => {
    it('clamps to the range', () => {
        expect(clampTo(-3, 0, 10, 0)).toBe(0)
        expect(clampTo(30, 0, 10, 0)).toBe(10)
        expect(clampTo(4, 0, 10, 0)).toBe(4)
    })

    it('rounds away float drift at the shown precision', () => {
        expect(clampTo(0.1 + 0.2, 0, 1, 2)).toBe(0.3)
    })
})

describe('snapTyped', () => {
    const range = { min: 0, max: 100, step: 5, decimals: 0 }

    it('rounds to the nearest step and clamps', () => {
        expect(snapTyped('42', range)).toBe(40)
        expect(snapTyped('43', range)).toBe(45)
        expect(snapTyped('250', range)).toBe(100)
        expect(snapTyped('-8', range)).toBe(0)
    })

    it('counts steps from min, not from zero', () => {
        expect(snapTyped('12', { min: 1, max: 20, step: 5, decimals: 0 })).toBe(11)
    })

    it('keeps the maximum even when it is off the step grid', () => {
        // 0..10 in steps of 4 has no step at 10, but typing the maximum must not drop to 8.
        expect(snapTyped('11', { min: 0, max: 10, step: 4, decimals: 0 })).toBe(10)
    })

    it('stays exact for fractional steps', () => {
        expect(snapTyped('0.3', { min: 0, max: 1, step: 0.1, decimals: 1 })).toBe(0.3)
        expect(snapTyped('0,26', { min: 0, max: 1, step: 0.05, decimals: 2 })).toBe(0.25)
    })

    it('gives null for unparseable text', () => {
        expect(snapTyped('', range)).toBeNull()
        expect(snapTyped('abc', range)).toBeNull()
    })

    it('uses a caller parser for values shown with a unit', () => {
        const parse = (text: string) => {
            const value = parseNumber(text.replace(/x$/, ''))

            return value === null ? null : value * 16
        }

        expect(snapTyped('1.5x', { min: 16, max: 160, step: 1, decimals: 0 }, parse)).toBe(24)
        expect(snapTyped('x', { min: 16, max: 160, step: 1, decimals: 0 }, parse)).toBeNull()
    })
})

describe('scaledParser', () => {
    // The device counts a gain in 1/16 steps and the row shows the factor
    const gain = (value: number) => `${Number((value / 16).toFixed(2))}x`

    it('reads a scaled text back into the raw value', () => {
        const parse = scaledParser(gain, 16, 160, 1)

        expect(parse?.('1.5x')).toBe(24)
        expect(parse?.('1.5')).toBe(24)
        expect(parse?.('10')).toBe(160)
    })

    it('gives null for text that holds no number', () => {
        expect(scaledParser(gain, 16, 160, 1)?.('x')).toBeNull()
    })

    it('accepts a plain number format', () => {
        const parse = scaledParser(value => `${value}`, 0, 100, 1)

        expect(parse?.('42')).toBe(42)
    })

    it('refuses a format that is not a fixed factor', () => {
        // Names for the ends and the middle cannot be typed back.
        const named = (value: number) => (value === 0 ? 'off' : value === 100 ? 'max' : `${value}`)

        expect(scaledParser(named, 0, 100, 1)).toBeNull()
        expect(scaledParser(value => `${value * value}`, 0, 100, 1)).toBeNull()
    })
})
