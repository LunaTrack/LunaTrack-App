import { NO_FAULTS, type SimFaults } from '$lib/api/types'

/** The fault rates, in the order the sliders show them. */
export const FAULT_RATE_FIELDS = [
    'dropRate',
    'duplicateRate',
    'reorderRate',
    'crcCorruptRate',
    'bitFlipRate',
    'dropControlReplyRate'
] as const satisfies readonly (keyof SimFaults)[]

export type FaultRateField = (typeof FAULT_RATE_FIELDS)[number]

export type FaultPresetId = 'clean' | 'lossy' | 'corrupting' | 'flaky'

/** Named fault mixes for the situations worth rehearsing. Every field is spelled out, so selecting one overwrites all sliders. */
export const FAULT_PRESETS: Record<FaultPresetId, Required<SimFaults>> = {
    clean: { ...NO_FAULTS },
    // Rates are per datagram at about 1800 per second per camera, so tenths of a percent already hurt.
    lossy: { ...NO_FAULTS, dropRate: 0.002, reorderRate: 0.001, duplicateRate: 0.0005 },
    corrupting: { ...NO_FAULTS, crcCorruptRate: 0.001, bitFlipRate: 0.001 },
    flaky: { ...NO_FAULTS, dropControlReplyRate: 0.3 }
}

/** The preset ids in the order the selector shows them. */
export const FAULT_PRESET_IDS: readonly FaultPresetId[] = ['clean', 'lossy', 'corrupting', 'flaky']

/**
 * Find the preset a set of faults equals.
 *
 * @param faults The current faults.
 * @returns The preset id, or null for a custom mix. The silent flag is ignored: it is a switch of its own.
 */
export function matchPreset(faults: Required<SimFaults>): FaultPresetId | null {
    return (
        FAULT_PRESET_IDS.find(id => FAULT_RATE_FIELDS.every(field => sameRate(FAULT_PRESETS[id][field], faults[field]))) ?? null
    )
}

/** Below the 0.01 % the stepper shows, two rates are the same; this also absorbs float noise from the slider curve. */
const RATE_TOLERANCE = 1e-6

/**
 * Whether two rates are equal for display and preset purposes.
 *
 * @param a A rate.
 * @param b Another rate.
 */
export function sameRate(a: number, b: number): boolean {
    return Math.abs(a - b) < RATE_TOLERANCE
}

/** Slider positions run 0 to SLIDER_MAX. */
export const SLIDER_MAX = 1000

/** Exponent of the slider curve: the first tenth of the travel covers rates up to 0.1 %. */
const SLIDER_CURVE = 3

/**
 * Map a slider position to a rate on a cubic curve, so the useful range below 1 % gets most of the travel.
 *
 * @param position Slider position, 0 to SLIDER_MAX.
 * @returns The rate, 0 to 1.
 */
export function sliderToRate(position: number): number {
    return (position / SLIDER_MAX) ** SLIDER_CURVE
}

/**
 * The inverse of `sliderToRate`.
 *
 * @param rate The rate, 0 to 1.
 * @returns The slider position, 0 to SLIDER_MAX.
 */
export function rateToSlider(rate: number): number {
    return Math.cbrt(Math.min(1, Math.max(0, rate))) * SLIDER_MAX
}
