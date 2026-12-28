import type { ConfigDomain, ConfigItem, ConfigParamSpec, ConfigParamSpecs, RestartResult } from '../api/types'
import { CP } from '../components/settings/params'
import { configKey, TARGET_GLOBAL } from '../state/config'
import { FACE_STREAM } from '../state/frames.svelte'

type Args = Record<string, unknown>

/** The capture parameters of a tracker, as the backend's table has them: name, range, default, and what else sets them apart. */
const CAPTURE: [keyof typeof CP, number, number, number, ('global' | 'stopped' | 'readOnly')[]?][] = [
    ['XCLK_KHZ', 10_000, 28_000, 24_615, ['global', 'stopped']],
    ['LED_PWM_HZ', 20_000, 100_000, 20_000, ['global']],
    ['LED_POLICY', 0, 2, 1, ['global']],
    ['TURBO_ENABLE', 0, 1, 0, ['global', 'stopped']],
    ['LED_DUTY', 0, 1000, 0],
    ['FLIP_X', 0, 1, 0],
    ['FLIP_Y', 0, 1, 0],
    ['ROI_SCALE', 0, 1, 0, ['stopped']],
    ['ROI_X', 0, 416, 48],
    ['ROI_Y', 0, 256, 8],
    ['AEC_ENABLE', 0, 1, 1],
    ['AEC_TARGET', 0, 255, 72],
    ['EXPOSURE_US', 1, 1_000_000, 10_000],
    ['GAIN', 16, 63, 20],
    ['BRIGHTNESS', -64, 64, 0],
    ['CONTRAST', 0, 200, 100],
    ['SHARPNESS', 0, 15, 3],
    ['DENOISE', 0, 7, 1],
    ['ANTI_BANDING', 0, 60, 0],
    ['VBLANK_ROWS', 5, 4095, 12, ['stopped']],
    ['HBLANK_PIXELS', 84, 4095, 306, ['stopped']],
    ['TEST_PATTERN', 0, 1, 0],
    ['FPS_TARGET', 0, 200, 0, ['stopped']],
    ['FPS_UNLOCK', 0, 1, 0, ['stopped']],
    ['ACTUAL_EXPOSURE_US', 0, 0, 0, ['readOnly']],
    ['ACTUAL_GAIN', 0, 0, 0, ['readOnly']],
    ['CHIP_ID', 0, 0, 0, ['readOnly']],
    ['FRAME_RATE', 0, 0, 0, ['readOnly']],
    ['FRAME_RATE_MAX', 0, 0, 0, ['readOnly']],
    ['READOUT_MODE', 0, 0, 0, ['readOnly']]
]

const SPECS: ConfigParamSpecs = {
    capture: CAPTURE.map(([name, min, max, initial, flags = []]): ConfigParamSpec => ({
        id: CP[name],
        name,
        kind: flags.includes('global') ? 'global' : 'camera',
        min,
        max,
        default: initial,
        faceDefault: name === 'ANTI_BANDING' ? 60 : initial,
        stopped: flags.includes('stopped'),
        readOnly: flags.includes('readOnly')
    })),
    device: []
}

/** A tracker's capture settings, at the defaults of a new one, so the forms and the crop popup work without a backend. */
export function createMockConfig() {
    const values = new Map<number, ConfigItem>()

    for (const spec of SPECS.capture) {
        const targets = spec.kind === 'global' ? [TARGET_GLOBAL] : [0, 1, 2]

        for (const target of targets) {
            const value = target === FACE_STREAM ? spec.faceDefault : spec.default

            values.set(configKey(spec.id, target), { param: spec.id, target, value })
        }
    }

    const write = (items: ConfigItem[]): ConfigItem[] => {
        for (const item of items) values.set(configKey(item.param, item.target), item)

        return items
    }

    /** What a camera has for a parameter. */
    const numeric = (param: number, target: number) => Number(values.get(configKey(param, target))?.value ?? 0)

    const handlers: Record<string, (args: Args) => unknown> = {
        config_param_specs: () => SPECS,
        get_config: args => ((args.domain as ConfigDomain) === 'capture' ? [...values.values()] : []),
        read_config: args =>
            (args.items as ConfigItem[]).map(item => values.get(configKey(item.param, item.target)) ?? { ...item, value: 0 }),
        set_config: args => write(args.items as ConfigItem[]),
        set_capture_restarting: (args): RestartResult => ({
            values: write(args.items as ConfigItem[]),
            setError: null,
            restartError: null
        }),
        save_config: () => null
    }

    return { handlers, numeric }
}
