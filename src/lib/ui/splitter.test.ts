import { describe, expect, it } from 'vitest'
import { resizeTo } from './splitter'

describe('resizeTo', () => {
    it('clamps to min..max when there is no collapse threshold', () => {
        // Without collapseAt a pane can be squeezed to min but never hidden.
        const limits = { min: 100, max: 400 }

        expect(resizeTo(250, limits)).toBe(250)
        expect(resizeTo(40, limits)).toBe(100)
        expect(resizeTo(0, limits)).toBe(100)
        expect(resizeTo(900, limits)).toBe(400)
    })

    it('snaps to the collapsed size below the threshold', () => {
        const limits = { min: 150, max: 300, collapseAt: 100 }

        expect(resizeTo(99, limits)).toBe(0)
        expect(resizeTo(-20, limits)).toBe(0)
    })

    it('uses the given collapsed size', () => {
        // The side rail collapses to an icon strip, not to nothing.
        const limits = { min: 150, max: 300, collapseAt: 100, collapsedSize: 64 }

        expect(resizeTo(60, limits)).toBe(64)
        expect(resizeTo(0, limits)).toBe(64)
    })

    it('gives min for a raw size between the threshold and min', () => {
        const limits = { min: 150, max: 300, collapseAt: 100, collapsedSize: 64 }

        expect(resizeTo(100, limits)).toBe(150)
        expect(resizeTo(149, limits)).toBe(150)
    })

    it('keeps sizes inside min..max above the threshold', () => {
        const limits = { min: 150, max: 300, collapseAt: 100 }

        expect(resizeTo(150, limits)).toBe(150)
        expect(resizeTo(220, limits)).toBe(220)
        expect(resizeTo(300, limits)).toBe(300)
        expect(resizeTo(5000, limits)).toBe(300)
    })

    it('is idempotent', () => {
        // Feeding a result back in must not move it, or a key press on a collapsed pane would drift.
        const limits = { min: 150, max: 300, collapseAt: 100, collapsedSize: 64 }

        for (const raw of [-5, 0, 64, 99, 100, 149, 150, 200, 300, 301]) {
            const once = resizeTo(raw, limits)

            expect(resizeTo(once, limits)).toBe(once)
        }
    })
})
