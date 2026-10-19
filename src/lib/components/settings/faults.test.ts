import { describe, expect, it } from 'vitest'
import { FAULT_PRESET_IDS, FAULT_PRESETS, FAULT_RATE_FIELDS, matchPreset } from './faults'

describe('FAULT_PRESETS', () => {
    // Property: a preset overwrites every slider, so none may leave a field out, and every rate is a probability.
    it.each(FAULT_PRESET_IDS)('%s is a full set of rates within 0 and 1', id => {
        const preset = FAULT_PRESETS[id]

        for (const field of FAULT_RATE_FIELDS) {
            expect(preset[field]).toBeGreaterThanOrEqual(0)
            expect(preset[field]).toBeLessThanOrEqual(1)
        }

        expect(typeof preset.silent).toBe('boolean')
    })

    // Property: the preset list and the preset table agree, or the selector would offer an unknown preset.
    it('lists every preset once', () => {
        expect([...FAULT_PRESET_IDS].sort()).toEqual(Object.keys(FAULT_PRESETS).sort())
    })
})

describe('matchPreset', () => {
    // Property: each preset recognises itself, so selecting it shows it as selected.
    it.each(FAULT_PRESET_IDS)('recognises %s', id => {
        expect(matchPreset(FAULT_PRESETS[id])).toBe(id)
    })

    // Property: editing one slider leaves the preset selector empty instead of claiming a preset that no longer applies.
    it('returns null once a rate is edited', () => {
        expect(matchPreset({ ...FAULT_PRESETS.lossy, dropRate: 0.06 })).toBeNull()
    })

    // Property: the silent switch is independent of the presets.
    it('ignores the silent flag', () => {
        expect(matchPreset({ ...FAULT_PRESETS.clean, silent: true })).toBe('clean')
    })
})
