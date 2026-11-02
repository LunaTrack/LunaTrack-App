import { describe, expect, it } from 'vitest'
import { grayToRgba, isPlainView } from './render'

describe('grayToRgba', () => {
    // Property: each gray value is replicated into R, G and B with opaque alpha.
    it('expands gray to opaque RGBA', () => {
        const rgba = new Uint8ClampedArray(8)
        grayToRgba(Uint8Array.of(0, 200), rgba)

        expect(Array.from(rgba)).toEqual([0, 0, 0, 255, 200, 200, 200, 255])
    })

    // Property: only the source pixels are written, so a reused larger buffer stays valid.
    it('leaves the rest of a larger destination untouched', () => {
        const rgba = new Uint8ClampedArray(8).fill(9)
        grayToRgba(Uint8Array.of(1), rgba)

        expect(Array.from(rgba)).toEqual([1, 1, 1, 255, 9, 9, 9, 9])
    })

    // Property: a destination that cannot hold the frame is rejected, not silently truncated.
    it('rejects a too-small destination', () => {
        expect(() => grayToRgba(new Uint8Array(2), new Uint8ClampedArray(7))).toThrow()
    })
})

describe('isPlainView', () => {
    it('takes the direct path only when nothing turns or scales', () => {
        const view = { rotationDeg: 0, zoomPercent: 100, padColor: '#000000' }

        expect(isPlainView(view)).toBe(true)
        expect(isPlainView({ ...view, rotationDeg: 82 })).toBe(false)
        expect(isPlainView({ ...view, zoomPercent: 70 })).toBe(false)
    })
})
