import { describe, expect, it } from 'vitest'
import type { FrameMessage } from '../api/frames'
import { FrameReader, pushFrame, viewHold } from './frames.svelte'

/** A frame of `stream`; the content does not matter here. */
function frame(stream: number): FrameMessage {
    return { stream, pixels: new Uint8Array(0) } as unknown as FrameMessage
}

describe('viewHold', () => {
    it('stays held until the last popup lets go', () => {
        const first = viewHold.hold()
        const second = viewHold.hold()

        first()
        expect(viewHold.held).toBe(true)

        second()
        expect(viewHold.held).toBe(false)
    })
})

describe('FrameReader', () => {
    it('gives every viewer each newest frame, so a popup does not starve the camera card', () => {
        const card = new FrameReader(0)
        const popup = new FrameReader(0)
        const sent = frame(0)

        pushFrame(sent)

        expect(card.next()).toBe(sent)
        expect(popup.next()).toBe(sent)
    })

    it('gives nothing until a newer frame arrives', () => {
        const reader = new FrameReader(1)

        pushFrame(frame(1))
        reader.next()

        expect(reader.next()).toBeNull()
    })

    it('skips frames a slow viewer missed', () => {
        const reader = new FrameReader(1)
        const newest = frame(1)

        pushFrame(frame(1))
        pushFrame(newest)

        expect(reader.next()).toBe(newest)
    })

    it('does not show a viewer a frame from before it started', () => {
        pushFrame(frame(2))

        expect(new FrameReader(2).next()).toBeNull()
    })
})
