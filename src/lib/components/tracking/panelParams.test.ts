import { describe, expect, it } from 'vitest'
import type { ConfigParamSpec } from '$lib/api/types'
import { CP, paramsOf } from '$lib/components/settings/params'
import {
    CAMERA_DEV_APPLIED,
    CAMERA_IMMEDIATE_PARAMS,
    captureParams,
    EXPOSURE_PARAMS,
    frameRateKeys,
    IMAGE_PARAMS,
    resetItems,
    roiItems,
    TILE_PARAMS,
    turboKeys
} from './panelParams'

describe('panelParams', () => {
    it('places every ordinary camera parameter in exactly one place, the panel or the tile', () => {
        const old = paramsOf('capture', 'camera', 'immediate', false)
        const shown = [...CAMERA_IMMEDIATE_PARAMS, ...TILE_PARAMS]

        expect([...shown].sort()).toEqual([...old].sort())
        expect(new Set(shown).size).toBe(shown.length)
    })

    it('keeps the sections apart', () => {
        const overlap = EXPOSURE_PARAMS.filter(param => IMAGE_PARAMS.includes(param) || TILE_PARAMS.includes(param))

        expect(overlap).toEqual([])
    })

    it('holds the developer rows back from the ordinary settings', () => {
        expect(CAMERA_DEV_APPLIED.length).toBeGreaterThan(0)
        expect(CAMERA_DEV_APPLIED.some(param => CAMERA_IMMEDIATE_PARAMS.includes(param))).toBe(false)

        const ordinary = captureParams(false)

        expect(captureParams(true).length).toBeGreaterThan(ordinary.length)
        expect(captureParams(true).slice(0, ordinary.length)).toEqual(ordinary)
    })
})

describe('resetItems', () => {
    const spec = (id: number, patch: Partial<ConfigParamSpec> = {}): ConfigParamSpec => ({
        id,
        name: `p${id}`,
        kind: 'camera',
        min: 0,
        max: 100,
        default: id * 10,
        faceDefault: id * 10,
        stopped: false,
        readOnly: false,
        ...patch
    })

    it('leaves out what cannot be written, so the all-or-none change goes through', () => {
        const specs = new Map([
            [1, spec(1)],
            [2, spec(2, { readOnly: true })],
            [3, spec(3, { kind: 'text' })],
            [4, spec(4, { stopped: true })]
        ])

        const items = resetItems(
            [1, 2, 3, 4, 5],
            2,
            param => specs.get(param),
            candidate => candidate.stopped
        )

        expect(items).toEqual([{ param: 1, target: 2, value: 10 }])
    })

    it('gives the face camera its own default, and the eyes the factory one', () => {
        const flicker = spec(CP.ANTI_BANDING, { default: 0, faceDefault: 60 })
        const valueFor = (target: number) =>
            resetItems(
                [CP.ANTI_BANDING],
                target,
                () => flicker,
                () => false
            )[0].value

        expect([0, 1, 2].map(valueFor)).toEqual([0, 0, 60])
    })
})

describe('frame rate keys', () => {
    it('reads the three figures of each camera named', () => {
        expect(frameRateKeys([1])).toEqual([
            { param: CP.FRAME_RATE, target: 1 },
            { param: CP.FRAME_RATE_MAX, target: 1 },
            { param: CP.READOUT_MODE, target: 1 }
        ])
        expect(frameRateKeys([0, 1, 2])).toHaveLength(9)
    })

    it('adds the camera clock for turbo mode, which takes it over', () => {
        const keys = turboKeys([0, 1, 2])

        expect(keys).toHaveLength(10)
        expect(keys.at(-1)).toEqual({ param: CP.XCLK_KHZ, target: 0xff })
    })
})

describe('roiItems', () => {
    it('sends the scale and the window as one request, scale first', () => {
        expect(roiItems(2, 1, 208, 128)).toEqual([
            { param: CP.ROI_SCALE, target: 2, value: 1 },
            { param: CP.ROI_X, target: 2, value: 208 },
            { param: CP.ROI_Y, target: 2, value: 128 }
        ])
    })
})
