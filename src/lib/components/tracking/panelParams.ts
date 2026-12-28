import type { ConfigItem, ConfigKey, ConfigParamSpec } from '$lib/api/types'
import { CP, paramsOf } from '$lib/components/settings/params'
import { TARGET_GLOBAL } from '$lib/state/config'
import { FACE_STREAM } from '$lib/state/frames.svelte'

/** Exposure: what the sensor collects. Flicker belongs here, since it only works with automatic exposure. */
export const EXPOSURE_PARAMS: readonly number[] = [CP.AEC_ENABLE, CP.AEC_TARGET, CP.GAIN, CP.EXPOSURE_US, CP.ANTI_BANDING]

/** Image: how the picture is rendered. */
export const IMAGE_PARAMS: readonly number[] = [CP.BRIGHTNESS, CP.CONTRAST, CP.SHARPNESS, CP.DENOISE]

/** Set from the camera tile, not the panel: the sensor flips and the IR LED next to it. */
export const TILE_PARAMS: readonly number[] = [CP.FLIP_X, CP.FLIP_Y, CP.LED_DUTY]

/** Parameters of a camera that act at once and sit in the panel, in the order the sections show them. */
export const CAMERA_IMMEDIATE_PARAMS: readonly number[] = [...EXPOSURE_PARAMS, ...IMAGE_PARAMS]

/** Developer parameters of a camera that wait for Apply: the blanking, which sets the sensor's timing. */
export const CAMERA_DEV_APPLIED = paramsOf('capture', 'camera', 'apply', true)

/** Developer parameters of a camera that act at once (the test image). */
export const CAMERA_DEV_LIVE = paramsOf('capture', 'camera', 'immediate', true)

/** Developer parameters of a camera that only report (chip ID). */
export const CAMERA_DEV_READ_ONLY = paramsOf('capture', 'camera', 'readOnly', true)

/**
 * The figures a camera reports about its frame rate, which a change of turbo mode, frame rate or crop scale moves.
 *
 * @param cameras The cameras to read.
 */
export function frameRateKeys(cameras: readonly number[]): ConfigKey[] {
    return cameras.flatMap(target => [CP.FRAME_RATE, CP.FRAME_RATE_MAX, CP.READOUT_MODE].map(param => ({ param, target })))
}

/**
 * What turbo mode changes: the frame rate figures of every camera, and the camera clock it takes over.
 *
 * @param cameras The cameras to read.
 */
export function turboKeys(cameras: readonly number[]): ConfigKey[] {
    return [...frameRateKeys(cameras), { param: CP.XCLK_KHZ, target: TARGET_GLOBAL }]
}

/**
 * A crop window as one request, so the scale and the window change together.
 *
 * @param camera Camera 0 to 2.
 * @param scale `ROI_SCALE`.
 * @param x Left column.
 * @param y Top row.
 */
export function roiItems(camera: number, scale: number, x: number, y: number): ConfigItem[] {
    return [
        { param: CP.ROI_SCALE, target: camera, value: scale },
        { param: CP.ROI_X, target: camera, value: x },
        { param: CP.ROI_Y, target: camera, value: y }
    ]
}

/**
 * The settings every camera shares that act at once, for the Global target: the LED policy, and in developer mode the
 * LED frequency.
 *
 * @param developer Whether developer mode is on.
 */
export function captureLiveParams(developer: boolean): number[] {
    return [
        ...paramsOf('capture', 'capture', 'immediate', false),
        ...(developer ? paramsOf('capture', 'capture', 'immediate', true) : [])
    ]
}

/**
 * The settings every camera shares that wait for Apply, since they set the sensor's timing: in developer mode the
 * camera clock. Turbo mode and the frame rate have their own controls.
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

        return [{ param, target, value: target === FACE_STREAM ? spec.faceDefault : spec.default }]
    })
}
