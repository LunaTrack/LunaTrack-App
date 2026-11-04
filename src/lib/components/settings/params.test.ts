import { describe, expect, it } from 'vitest'
import type { CaptureView, ConfigParamSpec } from '$lib/api/types'
import spec from '../../../../spec/v2/CONFIG_PARAMS.md?raw'
import { CAPTURE_UI, CP, DEVICE_UI, DP, gainLabel, isReading, paramBlock, paramsOf, txPowerLimit, type ParamUi } from './params'

/** The (number, name) rows of the part of the spec between two markers. */
function rows(text: string): [number, string][] {
    return [...text.matchAll(/^\| `0x([0-9A-F]+)` \| `([A-Z0-9_]+)`/gm)].map(([, id, name]) => [parseInt(id, 16), name])
}

const [captureText, deviceText] = spec.split('## Device domain')

/** A parameter as the backend describes it. */
function specOf(id: number, stopped: boolean): ConfigParamSpec {
    return { id, name: '', kind: 'camera', min: 0, max: 1, default: 0, stopped, readOnly: false }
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

        for (const state of states) expect(paramBlock('capture', stoppedOnly, state, true)).toBe('stopCapture')

        expect(paramBlock('capture', stoppedOnly, null, true)).toBe('stopCapture')
        expect(paramBlock('capture', stoppedOnly, 'stopped', true)).toBeNull()
    })

    it('blocks manual exposure while automatic exposure is on', () => {
        const exposure = specOf(CP.EXPOSURE_US, false)

        expect(paramBlock('capture', exposure, 'running', true)).toBe('aecOn')
        expect(paramBlock('capture', exposure, 'running', false)).toBeNull()
    })

    it('blocks flicker steps while automatic exposure is off', () => {
        const banding = specOf(CP.ANTI_BANDING, false)

        expect(paramBlock('capture', banding, 'running', false)).toBe('aecOff')
        expect(paramBlock('capture', banding, 'running', true)).toBeNull()
    })

    it('does not mistake a device parameter for a capture one with the same number', () => {
        // 0x18 is only a capture parameter, but numbers repeat between the domains.
        const device = specOf(CP.EXPOSURE_US, false)

        expect(paramBlock('device', device, 'running', true)).toBeNull()
    })
})
