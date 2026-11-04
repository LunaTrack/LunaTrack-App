import type { ConfigItem, ConfigParamSpec } from '$lib/api/types'
import { CP, paramsOf } from '$lib/components/settings/params'

/** Exposure: what the sensor collects. Flicker belongs here, since it only works with automatic exposure. */
export const EXPOSURE_PARAMS: readonly number[] = [CP.AEC_ENABLE, CP.AEC_TARGET, CP.GAIN, CP.EXPOSURE_US, CP.ANTI_BANDING]

/** Image: how the picture is rendered. */
export const IMAGE_PARAMS: readonly number[] = [CP.BRIGHTNESS, CP.CONTRAST, CP.SHARPNESS, CP.DENOISE]

/** Sensor and IR LED: the sensor's orientation and the LEDs next to it. */
export const SENSOR_PARAMS: readonly number[] = [CP.FLIP_X, CP.FLIP_Y, CP.LED_DUTY]

/** Parameters of a camera that act at once, in the order the sections show them. */
export const CAMERA_IMMEDIATE_PARAMS: readonly number[] = [...EXPOSURE_PARAMS, ...IMAGE_PARAMS, ...SENSOR_PARAMS]

/** Developer parameters of a camera that wait for Apply (blanking, test image). */
export const CAMERA_DEV_APPLIED = paramsOf('capture', 'camera', 'apply', true)

/** Developer parameters of a camera that only report (chip ID). */
export const CAMERA_DEV_READ_ONLY = paramsOf('capture', 'camera', 'readOnly', true)

/**
 * The settings every camera shares, for the Global target: the ordinary ones, and in developer mode the low-level ones.
 *
 * @param developer Whether developer mode is on.
 */
export function captureParams(developer: boolean): number[] {
    return [
        ...paramsOf('capture', 'capture', 'apply', false),
        ...(developer ? paramsOf('capture', 'capture', 'apply', true) : [])
    ]
}

/**
 * The values that take parameters of one target back to their defaults.
 *
 * @param params The parameters shown.
 * @param target The target they apply to.
 * @param specOf The table entry of a parameter.
 * @param blocked Whether a parameter cannot change right now. Those stay out, since a change is applied all or none.
 */
export function resetItems(
    params: readonly number[],
    target: number,
    specOf: (param: number) => ConfigParamSpec | undefined,
    blocked: (spec: ConfigParamSpec) => boolean
): ConfigItem[] {
    return params.flatMap(param => {
        const spec = specOf(param)

        if (!spec || spec.readOnly || spec.kind === 'text' || blocked(spec)) return []

        return [{ param, target, value: spec.default }]
    })
}
