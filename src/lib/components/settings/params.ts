import type { CaptureView, ConfigDomain, ConfigParamSpec, ConfigScalar } from '$lib/api/types'
import { m } from '$lib/paraglide/messages'
import { TARGET_GLOBAL } from '$lib/state/config'

/**
 * Which form shows a parameter. `encryption` has its own form, `raw` has one of its own in the camera form, `beside`
 * shows in the row of the setting it reports on, and `frameRate` is turbo mode and the frame rate, which have controls of
 * their own and are in no generic list.
 */
export type ParamPlace = 'camera' | 'framing' | 'capture' | 'device' | 'encryption' | 'raw' | 'beside' | 'frameRate'

/** How a change reaches the device. */
export type ParamWhen = 'immediate' | 'apply' | 'readOnly'

/** The control of a parameter. */
export type ParamControl =
    | { type: 'switch' }
    | { type: 'options'; options: () => { value: number; label: string }[] }
    | { type: 'slider' }
    | { type: 'stepper'; step: number }
    | { type: 'text' }
    | { type: 'readout' }
    | { type: 'custom' }

/** What the UI adds to a row of the parameter table. */
export interface ParamUi {
    /** Name as the spec writes it; a test holds it against the spec. */
    name: string
    place: ParamPlace
    when: ParamWhen
    /** Shown only in developer mode. */
    developer: boolean
    control: ParamControl
    label: () => string
    hint?: () => string
    /** Unit shown after the value. */
    suffix?: string
    /** The value as shown, where the plain number says little. */
    format?: (value: number) => string
    /** The read-only parameter that reports what is in effect for this one. */
    actual?: number
    /** The lowest value a read-only parameter really takes: below it, the device has nothing to report yet. */
    least?: number
    /** The highest value, where it depends on another global parameter and is below the spec's. */
    limit?: (read: (param: number) => ConfigScalar | undefined) => number
}

/** Capture parameter numbers. */
export const CP = {
    XCLK_KHZ: 0x01,
    LED_PWM_HZ: 0x02,
    LED_POLICY: 0x03,
    TURBO_ENABLE: 0x04,
    LED_DUTY: 0x10,
    FLIP_X: 0x11,
    FLIP_Y: 0x12,
    ROI_SCALE: 0x13,
    ROI_X: 0x14,
    ROI_Y: 0x15,
    AEC_ENABLE: 0x16,
    AEC_TARGET: 0x17,
    EXPOSURE_US: 0x18,
    GAIN: 0x19,
    BRIGHTNESS: 0x1a,
    CONTRAST: 0x1b,
    SHARPNESS: 0x1c,
    DENOISE: 0x1d,
    ANTI_BANDING: 0x1e,
    VBLANK_ROWS: 0x1f,
    HBLANK_PIXELS: 0x20,
    TEST_PATTERN: 0x21,
    FPS_TARGET: 0x22,
    FPS_UNLOCK: 0x23,
    RAW_REG: 0x30,
    ACTUAL_EXPOSURE_US: 0x40,
    ACTUAL_GAIN: 0x41,
    CHIP_ID: 0x42,
    FRAME_RATE: 0x43,
    FRAME_RATE_MAX: 0x44,
    READOUT_MODE: 0x45
} as const

/** Device parameter numbers. */
export const DP = {
    DATA_ENCRYPTION: 0x01,
    LOG_FORWARD: 0x02,
    LOG_LEVEL_C5: 0x03,
    LOG_LEVEL_AG32: 0x04,
    DISCOVERY_ENABLE: 0x05,
    WIFI_TX_POWER: 0x06,
    WIFI_BAND: 0x07,
    STATUS_LED_BRIGHTNESS: 0x08,
    STATUS_LED_CAPTURE_OFF: 0x09,
    DEBUG_ENABLE: 0x0a,
    DEVICE_NAME: 0x20
} as const

/** A row of the table below. */
function row(
    name: string,
    place: ParamPlace,
    when: ParamWhen,
    control: ParamControl,
    label: () => string,
    extra: Partial<Pick<ParamUi, 'developer' | 'hint' | 'suffix' | 'format' | 'actual' | 'least' | 'limit'>> = {}
): ParamUi {
    return { name, place, when, control, label, developer: false, ...extra }
}

/**
 * The highest `WIFI_TX_POWER` of a band. Both can land on 5 GHz, so it has that limit.
 *
 * @param band The `WIFI_BAND` value.
 */
export function txPowerLimit(band: number): number {
    return band === 1 ? 19 : 18
}

const SWITCH: ParamControl = { type: 'switch' }
const SLIDER: ParamControl = { type: 'slider' }
const READOUT: ParamControl = { type: 'readout' }

/**
 * A gain as the factor it means: the device counts in 1/16 steps.
 *
 * @param value The parameter's value.
 */
export function gainLabel(value: number): string {
    return `${Number((value / 16).toFixed(2))}x`
}

/**
 * A frame rate as the user reads it: the device counts in 1/100 fps.
 *
 * @param value The parameter's value.
 */
export function frameRateLabel(value: number): string {
    return (value / 100).toFixed(1)
}

/**
 * Whether a read-only parameter has something to report. Before the first capture it holds a value no sensor can be at.
 *
 * @param row The parameter's row.
 * @param value The value read, if any.
 */
export function isReading(row: ParamUi, value: ConfigScalar | undefined): boolean {
    return typeof value === 'number' && value >= (row.least ?? -Infinity)
}

/** The levels the device logs at. */
const logLevels = () => [
    { value: 0, label: m.config_log_error() },
    { value: 1, label: m.config_log_warning() },
    { value: 2, label: m.config_log_info() },
    { value: 3, label: m.config_log_debug() }
]

/** UI of the capture parameters, by number. */
export const CAPTURE_UI: Readonly<Record<number, ParamUi>> = {
    [CP.XCLK_KHZ]: row('XCLK_KHZ', 'capture', 'apply', { type: 'stepper', step: 1000 }, () => m.config_xclk(), {
        developer: true,
        hint: () => m.config_xclk_hint(),
        suffix: 'kHz'
    }),
    [CP.LED_PWM_HZ]: row('LED_PWM_HZ', 'capture', 'immediate', { type: 'stepper', step: 1000 }, () => m.config_led_pwm(), {
        developer: true,
        suffix: 'Hz'
    }),
    [CP.LED_POLICY]: row(
        'LED_POLICY',
        'capture',
        'immediate',
        {
            type: 'options',
            options: () => [
                { value: 0, label: m.config_led_policy_off() },
                { value: 1, label: m.config_led_policy_capture() },
                { value: 2, label: m.config_led_policy_always() }
            ]
        },
        () => m.config_led_policy(),
        { hint: () => m.config_led_policy_hint() }
    ),
    [CP.TURBO_ENABLE]: row('TURBO_ENABLE', 'frameRate', 'apply', { type: 'custom' }, () => m.config_turbo(), {
        hint: () => m.config_turbo_hint()
    }),
    [CP.LED_DUTY]: row('LED_DUTY', 'camera', 'immediate', SLIDER, () => m.config_led_duty(), {
        hint: () => m.config_led_duty_hint(),
        suffix: '‰'
    }),
    [CP.FLIP_X]: row('FLIP_X', 'camera', 'immediate', SWITCH, () => m.config_flip_x()),
    [CP.FLIP_Y]: row('FLIP_Y', 'camera', 'immediate', SWITCH, () => m.config_flip_y()),
    [CP.ROI_SCALE]: row('ROI_SCALE', 'framing', 'immediate', { type: 'custom' }, () => m.config_roi_scale()),
    [CP.ROI_X]: row('ROI_X', 'framing', 'immediate', { type: 'custom' }, () => m.config_roi_x()),
    [CP.ROI_Y]: row('ROI_Y', 'framing', 'immediate', { type: 'custom' }, () => m.config_roi_y()),
    [CP.AEC_ENABLE]: row('AEC_ENABLE', 'camera', 'immediate', SWITCH, () => m.config_aec(), {
        hint: () => m.config_aec_hint()
    }),
    [CP.AEC_TARGET]: row('AEC_TARGET', 'camera', 'immediate', SLIDER, () => m.config_aec_target()),
    [CP.EXPOSURE_US]: row('EXPOSURE_US', 'camera', 'immediate', { type: 'stepper', step: 1000 }, () => m.config_exposure(), {
        suffix: 'µs',
        actual: CP.ACTUAL_EXPOSURE_US
    }),
    [CP.GAIN]: row('GAIN', 'camera', 'immediate', SLIDER, () => m.config_gain(), {
        format: gainLabel,
        actual: CP.ACTUAL_GAIN
    }),
    [CP.BRIGHTNESS]: row('BRIGHTNESS', 'camera', 'immediate', SLIDER, () => m.config_brightness()),
    [CP.CONTRAST]: row('CONTRAST', 'camera', 'immediate', SLIDER, () => m.config_contrast(), {
        suffix: '%'
    }),
    [CP.SHARPNESS]: row('SHARPNESS', 'camera', 'immediate', { type: 'stepper', step: 1 }, () => m.config_sharpness()),
    [CP.DENOISE]: row('DENOISE', 'camera', 'immediate', { type: 'stepper', step: 1 }, () => m.config_denoise()),
    [CP.ANTI_BANDING]: row(
        'ANTI_BANDING',
        'camera',
        'immediate',
        {
            type: 'options',
            options: () => [
                { value: 0, label: m.config_off() },
                { value: 50, label: '50 Hz' },
                { value: 60, label: '60 Hz' }
            ]
        },
        () => m.config_anti_banding()
    ),
    [CP.VBLANK_ROWS]: row('VBLANK_ROWS', 'camera', 'apply', { type: 'stepper', step: 10 }, () => m.config_vblank(), {
        developer: true
    }),
    [CP.HBLANK_PIXELS]: row('HBLANK_PIXELS', 'camera', 'apply', { type: 'stepper', step: 10 }, () => m.config_hblank(), {
        developer: true
    }),
    [CP.TEST_PATTERN]: row('TEST_PATTERN', 'camera', 'immediate', SWITCH, () => m.config_test_pattern(), { developer: true }),
    [CP.FPS_TARGET]: row('FPS_TARGET', 'frameRate', 'apply', { type: 'custom' }, () => m.config_fps_target()),
    [CP.FPS_UNLOCK]: row('FPS_UNLOCK', 'frameRate', 'apply', { type: 'custom' }, () => m.config_fps_unlock()),
    [CP.RAW_REG]: row('RAW_REG', 'raw', 'apply', { type: 'custom' }, () => m.config_raw_reg(), { developer: true }),
    [CP.ACTUAL_EXPOSURE_US]: row('ACTUAL_EXPOSURE_US', 'beside', 'readOnly', READOUT, () => m.config_actual_exposure(), {
        suffix: 'µs',
        least: 1
    }),
    [CP.ACTUAL_GAIN]: row('ACTUAL_GAIN', 'beside', 'readOnly', READOUT, () => m.config_actual_gain(), {
        format: gainLabel,
        least: 16
    }),
    [CP.CHIP_ID]: row('CHIP_ID', 'camera', 'readOnly', READOUT, () => m.config_chip_id(), { developer: true }),
    [CP.FRAME_RATE]: row('FRAME_RATE', 'frameRate', 'readOnly', READOUT, () => m.config_frame_rate(), {
        suffix: 'fps',
        format: frameRateLabel
    }),
    [CP.FRAME_RATE_MAX]: row('FRAME_RATE_MAX', 'frameRate', 'readOnly', READOUT, () => m.config_frame_rate_max(), {
        suffix: 'fps',
        format: frameRateLabel
    }),
    [CP.READOUT_MODE]: row('READOUT_MODE', 'frameRate', 'readOnly', READOUT, () => m.config_readout_mode())
}

/** UI of the device parameters, by number. */
export const DEVICE_UI: Readonly<Record<number, ParamUi>> = {
    [DP.DATA_ENCRYPTION]: row('DATA_ENCRYPTION', 'encryption', 'apply', { type: 'custom' }, () => m.config_encryption()),
    [DP.LOG_FORWARD]: row(
        'LOG_FORWARD',
        'device',
        'apply',
        {
            type: 'options',
            options: () => [
                { value: 0, label: m.config_off() },
                { value: 1, label: 'C5' },
                { value: 2, label: 'AG32' },
                { value: 3, label: m.config_log_both() }
            ]
        },
        () => m.config_log_forward(),
        { developer: true }
    ),
    [DP.LOG_LEVEL_C5]: row(
        'LOG_LEVEL_C5',
        'device',
        'apply',
        { type: 'options', options: logLevels },
        () => m.config_log_level_c5(),
        { developer: true }
    ),
    [DP.LOG_LEVEL_AG32]: row(
        'LOG_LEVEL_AG32',
        'device',
        'apply',
        { type: 'options', options: logLevels },
        () => m.config_log_level_ag32(),
        { developer: true }
    ),
    [DP.DISCOVERY_ENABLE]: row('DISCOVERY_ENABLE', 'device', 'apply', SWITCH, () => m.config_discovery(), {
        hint: () => m.config_discovery_hint()
    }),
    [DP.WIFI_TX_POWER]: row('WIFI_TX_POWER', 'device', 'apply', { type: 'stepper', step: 1 }, () => m.config_wifi_power(), {
        hint: () => m.config_wifi_power_hint(),
        suffix: 'dBm',
        limit: read => txPowerLimit(Number(read(DP.WIFI_BAND)))
    }),
    [DP.WIFI_BAND]: row(
        'WIFI_BAND',
        'device',
        'apply',
        {
            type: 'options',
            options: () => [
                { value: 0, label: '5 GHz' },
                { value: 1, label: '2.4 GHz' },
                { value: 2, label: m.config_wifi_band_both() }
            ]
        },
        () => m.config_wifi_band(),
        { hint: () => m.config_wifi_band_hint() }
    ),
    [DP.STATUS_LED_BRIGHTNESS]: row('STATUS_LED_BRIGHTNESS', 'device', 'apply', { type: 'stepper', step: 8 }, () =>
        m.config_status_led()
    ),
    [DP.STATUS_LED_CAPTURE_OFF]: row('STATUS_LED_CAPTURE_OFF', 'device', 'apply', SWITCH, () => m.config_status_led_off(), {
        hint: () => m.config_status_led_off_hint()
    }),
    [DP.DEBUG_ENABLE]: row('DEBUG_ENABLE', 'device', 'apply', SWITCH, () => m.config_debug_enable(), {
        developer: true,
        hint: () => m.config_debug_enable_hint()
    }),
    [DP.DEVICE_NAME]: row('DEVICE_NAME', 'device', 'apply', { type: 'text' }, () => m.config_device_name())
}

/** The UI table of a domain. */
export function uiOf(domain: ConfigDomain): Readonly<Record<number, ParamUi>> {
    return domain === 'capture' ? CAPTURE_UI : DEVICE_UI
}

/**
 * The parameters of a form, in table order, without those for developers unless wanted.
 *
 * @param domain The domain.
 * @param place The form.
 * @param when Which kind of change.
 * @param developer Whether to list developer parameters instead of the ordinary ones.
 */
export function paramsOf(domain: ConfigDomain, place: ParamPlace, when: ParamWhen, developer: boolean): number[] {
    return Object.entries(uiOf(domain))
        .filter(([, ui]) => ui.place === place && ui.when === when && ui.developer === developer)
        .map(([param]) => Number(param))
}

/** Why a parameter cannot change right now. */
export type ParamBlock = 'stopCapture' | 'aecOn' | 'aecOff' | 'turbo'

/** What else decides whether a parameter can change: the state of the form's camera and of turbo mode. */
export interface ParamBlockOptions {
    /** Whether the form's camera has automatic exposure on. */
    aecOn?: boolean
    /** Whether turbo mode is on, which takes over the camera clock. */
    turbo?: boolean
    /** Whether the form's camera is a turbo camera (turbo on and a frame rate target), which takes over its blanking. */
    turboCamera?: boolean
}

/**
 * The turbo inputs of {@link paramBlock}, read from a store's values.
 *
 * @param numeric Reads a value as a number: parameter, then target.
 * @param camera The form's camera; a global form passes its global target, which has no frame rate target and so is never a turbo camera.
 */
export function turboOptions(
    numeric: (param: number, target: number) => number,
    camera: number
): Required<Pick<ParamBlockOptions, 'turbo' | 'turboCamera'>> {
    const turbo = numeric(CP.TURBO_ENABLE, TARGET_GLOBAL) !== 0

    return { turbo, turboCamera: turbo && numeric(CP.FPS_TARGET, camera) !== 0 }
}

/**
 * Whether a parameter can change now. A stopped-only one needs exactly `stopped`: the device also refuses it in
 * `fault`, `starting` and `stopping`. Turbo mode comes first, since it holds whatever the capture state.
 *
 * @param domain The domain of the parameter.
 * @param spec The parameter.
 * @param capture The capture state.
 * @param options The state of the form's camera and of turbo mode.
 */
export function paramBlock(
    domain: ConfigDomain,
    spec: ConfigParamSpec,
    capture: CaptureView | null,
    options: ParamBlockOptions = {}
): ParamBlock | null {
    const { aecOn = false, turbo = false, turboCamera = false } = options

    if (domain === 'capture') {
        if (spec.id === CP.XCLK_KHZ && turbo) return 'turbo'
        if ((spec.id === CP.HBLANK_PIXELS || spec.id === CP.VBLANK_ROWS) && turboCamera) return 'turbo'
    }

    if (spec.stopped && capture !== 'stopped') return 'stopCapture'
    if (domain !== 'capture') return null

    if (spec.id === CP.EXPOSURE_US && aecOn) return 'aecOn'
    if (spec.id === CP.ANTI_BANDING && !aecOn) return 'aecOff'

    return null
}

/** Text of a {@link ParamBlock}. */
export function paramBlockLabel(block: ParamBlock): string {
    switch (block) {
        case 'stopCapture':
            return m.config_stop_to_change()
        case 'aecOn':
            return m.config_aec_on_note()
        case 'aecOff':
            return m.config_aec_off_note()
        case 'turbo':
            return m.config_turbo_sets_note()
    }
}
