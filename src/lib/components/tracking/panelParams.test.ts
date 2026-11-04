import { describe, expect, it } from 'vitest'
import type { ConfigParamSpec } from '$lib/api/types'
import { paramsOf } from '$lib/components/settings/params'
import {
    CAMERA_DEV_APPLIED,
    CAMERA_IMMEDIATE_PARAMS,
    captureParams,
    EXPOSURE_PARAMS,
    IMAGE_PARAMS,
    resetItems,
    SENSOR_PARAMS
} from './panelParams'

describe('panelParams', () => {
    it('places every ordinary camera parameter of the old popup in exactly one section', () => {
        const old = paramsOf('capture', 'camera', 'immediate', false)

        expect([...CAMERA_IMMEDIATE_PARAMS].sort()).toEqual([...old].sort())
        expect(new Set(CAMERA_IMMEDIATE_PARAMS).size).toBe(CAMERA_IMMEDIATE_PARAMS.length)
    })

    it('keeps the sections apart', () => {
        const overlap = EXPOSURE_PARAMS.filter(param => IMAGE_PARAMS.includes(param) || SENSOR_PARAMS.includes(param))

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
})
