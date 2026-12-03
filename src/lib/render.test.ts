import { describe, expect, it } from 'vitest'
import { frameMean, grayToRgba, isFullCrop } from './render'
import { FULL_CROP } from './state/settings'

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

describe('isFullCrop', () => {
    // Property: only the exact whole-frame crop skips the resampling path; any one field off counts as cropped.
    it('takes the direct path only for the whole frame', () => {
        expect(isFullCrop(FULL_CROP)).toBe(true)

        for (const field of ['centerX', 'centerY', 'width', 'height', 'angleDeg'] as const) {
            expect(isFullCrop({ ...FULL_CROP, [field]: FULL_CROP[field] + 1 })).toBe(false)
        }
    })
})

describe('frameMean', () => {
    // Property: the mean of the pixels, rounded to the nearest value; an empty frame has mean 0.
    it('averages the pixels and gives 0 for none', () => {
        expect(frameMean(Uint8Array.of(0, 0, 200, 201))).toBe(100)
        expect(frameMean(new Uint8Array(0))).toBe(0)
    })
})
