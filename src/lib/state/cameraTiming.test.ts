import { afterEach, describe, expect, it } from 'vitest'
import { cameraTiming } from './cameraTiming.svelte'
import { onDeviceEvent, onReconnected } from './config.svelte'

afterEach(() => cameraTiming.clear())

describe('timing margin notices', () => {
    it('notes the camera the device named, and only that one', () => {
        onDeviceEvent({ kind: 'cameraTimingMargin', camera: 1, hblank: 400, steps: 2 })

        expect(cameraTiming.has(1)).toBe(true)
        expect(cameraTiming.has(0)).toBe(false)
    })

    it('ends when the AG32 reboots, since the timing starts over', () => {
        onDeviceEvent({ kind: 'cameraTimingMargin', camera: 2, hblank: 400, steps: 1 })
        onDeviceEvent({ kind: 'ag32Rebooted' })

        expect(cameraTiming.has(2)).toBe(false)
    })

    it('ends when the connection or the device changes', () => {
        onDeviceEvent({ kind: 'cameraTimingMargin', camera: 0, hblank: 400, steps: 1 })
        onReconnected('a1b2')

        expect(cameraTiming.has(0)).toBe(false)
    })
})
