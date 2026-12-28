import { describe, expect, it } from 'vitest'
import type { CaptureView, ConfigParamSpec } from '$lib/api/types'
import spec from '../../../../spec/v2/CONFIG_PARAMS.md?raw'
import {
    CAPTURE_UI,
    CP,
    DEVICE_UI,
    DP,
    frameRateLabel,
    gainLabel,
    isReading,
    paramBlock,
    paramsOf,
    turboOptions,
    txPowerLimit,
    type ParamUi
} from './params'

/** The (number, name) rows of the part of the spec between two markers. */
function rows(text: string): [number, string][] {
    return [...text.matchAll(/^\| `0x([0-9A-F]+)` \| `([A-Z0-9_]+)`/gm)].map(([, id, name]) => [parseInt(id, 16), name])
}

const [captureText, deviceText] = spec.split('## Device domain')

/** A parameter as the backend describes it. */
function specOf(id: number, stopped: boolean): ConfigParamSpec {
    return { id, name: '', kind: 'camera', min: 0, max: 1, default: 0, faceDefault: 0, stopped, readOnly: false }
}

describe('parameter metadata', () => {
    const check = (text: string, table: Readonly<Record<number, ParamUi>>, skip: string[]) => {
        const expected = rows(text).filter(([, name]) => !skip.includes(name))
        const actual = Object.entries(table).map(([id, ui]): [number, string] => [Number(id), ui.name])

        const order = (list: [number, string][]) => [...list].sort((a, b) => a[0] - b[0])
        expect(order(actual)).toEqual(order(expected))
    }

    it('has a row for every capture parameter of the spec, under its name', () => {
        check(captureText, CAPTURE_UI, [])
    })

    it('has a row for every device parameter of the spec, under its name', () => {
        // CONFIRM is a confirmation entry, not a setting.
        check(deviceText, DEVICE_UI, ['CONFIRM'])
    })
})

describe('placement', () => {
    it('sends what the user tunes while watching right away', () => {
        expect(paramsOf('capture', 'camera', 'immediate', false).sort()).toEqual(
            [
                CP.LED_DUTY,
                CP.FLIP_X,
                CP.FLIP_Y,
                CP.AEC_ENABLE,
                CP.AEC_TARGET,
                CP.EXPOSURE_US,
                CP.GAIN,
                CP.BRIGHTNESS,
                CP.CONTRAST,
                CP.SHARPNESS,
                CP.DENOISE,
                CP.ANTI_BANDING
            ].sort()
        )
    })

    it('leaves nothing for the ordinary camera form to wait for Apply', () => {
        expect(paramsOf('capture', 'camera', 'apply', false)).toEqual([])
    })

    it('shows what is in effect beside its setting, not as an entry of its own', () => {
        expect(CAPTURE_UI[CP.GAIN].actual).toBe(CP.ACTUAL_GAIN)
        expect(CAPTURE_UI[CP.EXPOSURE_US].actual).toBe(CP.ACTUAL_EXPOSURE_US)
        expect(paramsOf('capture', 'camera', 'readOnly', false)).toEqual([])
    })

    it('takes readings below 1x and 1 µs for nothing to report yet', () => {
        const gain = CAPTURE_UI[CP.ACTUAL_GAIN]
        const exposure = CAPTURE_UI[CP.ACTUAL_EXPOSURE_US]

        expect(isReading(gain, -1)).toBe(false)
        expect(isReading(gain, 15)).toBe(false)
        expect(isReading(gain, 16)).toBe(true)
        expect(isReading(exposure, -1)).toBe(false)
        expect(isReading(exposure, 0)).toBe(false)
        expect(isReading(exposure, 1)).toBe(true)
        expect(isReading(exposure, undefined)).toBe(false)
    })

    it('hides the low-level parameters unless asked for', () => {
        const ordinary = paramsOf('device', 'device', 'apply', false)

        expect(ordinary).not.toContain(DP.DEBUG_ENABLE)
        expect(paramsOf('device', 'device', 'apply', true)).toContain(DP.DEBUG_ENABLE)
    })

    it('keeps encryption out of the device form, since it has its own', () => {
        expect(paramsOf('device', 'device', 'apply', false)).not.toContain(DP.DATA_ENCRYPTION)
    })
})

describe('txPowerLimit', () => {
    it('allows 19 dBm only with 2.4 GHz alone', () => {
        expect(txPowerLimit(0)).toBe(18)
        expect(txPowerLimit(1)).toBe(19)
        expect(txPowerLimit(2)).toBe(18)
    })
})

describe('gainLabel', () => {
    it('shows the factor the 1/16 steps mean, without trailing zeros', () => {
        expect(gainLabel(16)).toBe('1x')
        expect(gainLabel(20)).toBe('1.25x')
        expect(gainLabel(63)).toBe('3.94x')
    })
})

describe('paramBlock', () => {
    const stoppedOnly = specOf(CP.VBLANK_ROWS, true)

    it('allows a stopped-only parameter only in exactly stopped', () => {
        const states: CaptureView[] = ['starting', 'running', 'stopping', 'fault']

        for (const state of states) expect(paramBlock('capture', stoppedOnly, state)).toBe('stopCapture')

        expect(paramBlock('capture', stoppedOnly, null)).toBe('stopCapture')
        expect(paramBlock('capture', stoppedOnly, 'stopped')).toBeNull()
    })

    it('blocks manual exposure while automatic exposure is on', () => {
        const exposure = specOf(CP.EXPOSURE_US, false)

        expect(paramBlock('capture', exposure, 'running', { aecOn: true })).toBe('aecOn')
        expect(paramBlock('capture', exposure, 'running')).toBeNull()
    })

    it('blocks flicker steps while automatic exposure is off', () => {
        const banding = specOf(CP.ANTI_BANDING, false)

        expect(paramBlock('capture', banding, 'running')).toBe('aecOff')
        expect(paramBlock('capture', banding, 'running', { aecOn: true })).toBeNull()
    })

    it('does not mistake a device parameter for a capture one with the same number', () => {
        // 0x18 is only a capture parameter, but numbers repeat between the domains.
        const device = specOf(CP.EXPOSURE_US, false)

        expect(paramBlock('device', device, 'running', { aecOn: true, turbo: true, turboCamera: true })).toBeNull()
    })
})

describe('paramBlock in turbo mode', () => {
    const clock = specOf(CP.XCLK_KHZ, true)
    const hblank = specOf(CP.HBLANK_PIXELS, true)
    const vblank = specOf(CP.VBLANK_ROWS, true)

    it('holds the camera clock while turbo is on, whatever the capture state', () => {
        expect(paramBlock('capture', clock, 'stopped', { turbo: true })).toBe('turbo')
        expect(paramBlock('capture', clock, 'running', { turbo: true })).toBe('turbo')
        expect(paramBlock('capture', clock, 'stopped')).toBeNull()
        expect(paramBlock('capture', clock, 'running')).toBe('stopCapture')
    })

    it('holds the blanking of a turbo camera only, not of a Standard one', () => {
        for (const spec of [hblank, vblank]) {
            expect(paramBlock('capture', spec, 'stopped', { turbo: true, turboCamera: true })).toBe('turbo')
            expect(paramBlock('capture', spec, 'stopped', { turbo: true })).toBeNull()
        }
    })

    it('leaves the clock and blanking of the device domain alone', () => {
        expect(paramBlock('device', specOf(CP.XCLK_KHZ, false), 'running', { turbo: true, turboCamera: true })).toBeNull()
    })

    it('calls a camera a turbo camera when turbo is on and it has a target', () => {
        const values = new Map([
            [`${CP.TURBO_ENABLE}:255`, 1],
            [`${CP.FPS_TARGET}:0`, 60]
        ])
        const numeric = (param: number, target: number) => values.get(`${param}:${target}`) ?? 0

        expect(turboOptions(numeric, 0)).toEqual({ turbo: true, turboCamera: true })
        expect(turboOptions(numeric, 1)).toEqual({ turbo: true, turboCamera: false })
        expect(turboOptions(() => 0, 0)).toEqual({ turbo: false, turboCamera: false })
    })
})

describe('frame rate parameters', () => {
    it('keeps turbo mode and the frame rate out of every generic form', () => {
        const turbo: number[] = [CP.TURBO_ENABLE, CP.FPS_TARGET, CP.FPS_UNLOCK, CP.FRAME_RATE, CP.FRAME_RATE_MAX, CP.READOUT_MODE]
        const generic = (['camera', 'framing', 'capture', 'device', 'raw', 'beside'] as const).flatMap(place =>
            (['immediate', 'apply', 'readOnly'] as const).flatMap(when =>
                [false, true].flatMap(developer => paramsOf('capture', place, when, developer))
            )
        )

        expect(generic.filter(param => turbo.includes(param))).toEqual([])
        expect(turbo.every(param => CAPTURE_UI[param].place === 'frameRate')).toBe(true)
    })

    it('shows a frame rate with one decimal, from the 1/100 fps the device counts in', () => {
        expect(frameRateLabel(5990)).toBe('59.9')
        expect(frameRateLabel(2460)).toBe('24.6')
        expect(frameRateLabel(12000)).toBe('120.0')
    })
})
