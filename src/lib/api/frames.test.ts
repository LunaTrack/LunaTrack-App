import { describe, expect, it, vi } from 'vitest'

// frames.ts imports the Tauri runtime for subscribeFrames; parseFrame itself is pure.
vi.mock('@tauri-apps/api/core', () => ({ Channel: class {}, invoke: vi.fn() }))

import { FRAME_HEADER_BYTES, FRAME_MESSAGE_BYTES, FRAME_PIXELS, parseFrame } from './frames'

/** Build a frame message with the documented layout. */
function makeFrame(stream: number, epoch: number, frameIndex: bigint, fill = 0): ArrayBuffer {
    const buf = new ArrayBuffer(FRAME_MESSAGE_BYTES)
    const view = new DataView(buf)
    view.setUint8(0, stream)
    view.setUint16(2, epoch, true)
    view.setBigUint64(4, frameIndex, true)
    new Uint8Array(buf, FRAME_HEADER_BYTES).fill(fill)

    return buf
}

describe('parseFrame', () => {
    // Property: header fields are decoded from their documented offsets and byte order.
    it('reads stream, epoch and frame index from the header', () => {
        const frame = parseFrame(makeFrame(2, 0x1234, 77n))

        expect(frame.stream).toBe(2)
        expect(frame.epoch).toBe(0x1234)
        expect(frame.frameIndex).toBe(77n)
    })

    // Property: the pixels are a zero-copy view of the 224x224 region after the header.
    it('exposes the pixels as a view into the same buffer', () => {
        const buf = makeFrame(0, 1, 0n, 0xab)
        const frame = parseFrame(buf)

        expect(frame.pixels.length).toBe(FRAME_PIXELS)
        expect(frame.pixels.buffer).toBe(buf)
        expect(frame.pixels.byteOffset).toBe(FRAME_HEADER_BYTES)
        expect(frame.pixels[0]).toBe(0xab)
        expect(frame.pixels[FRAME_PIXELS - 1]).toBe(0xab)
    })

    // Property: a u64 above 2^53 keeps full precision.
    it('keeps a large u64 frame index exact', () => {
        const big = 0xfedcba9876543210n

        expect(parseFrame(makeFrame(1, 0, big)).frameIndex).toBe(big)
    })

    // Property: the epoch uses all 16 bits, little-endian.
    it('decodes the maximum epoch', () => {
        expect(parseFrame(makeFrame(0, 0xffff, 0n)).epoch).toBe(0xffff)
    })

    // Property: any size other than the exact message size is rejected.
    it.each([0, 12, FRAME_MESSAGE_BYTES - 1, FRAME_MESSAGE_BYTES + 1])('rejects a %i byte message', size => {
        expect(() => parseFrame(new ArrayBuffer(size))).toThrow(/bytes/)
    })
})
