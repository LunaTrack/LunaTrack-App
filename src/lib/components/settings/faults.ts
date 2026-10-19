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
    lossy: { ...NO_FAULTS, dropRate: 0.05, reorderRate: 0.02, duplicateRate: 0.01 },
    corrupting: { ...NO_FAULTS, crcCorruptRate: 0.02, bitFlipRate: 0.02 },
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
    return FAULT_PRESET_IDS.find(id => FAULT_RATE_FIELDS.every(field => FAULT_PRESETS[id][field] === faults[field])) ?? null
}
