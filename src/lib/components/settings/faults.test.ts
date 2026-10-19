import { describe, expect, it } from 'vitest'
import { FAULT_PRESET_IDS, FAULT_PRESETS, FAULT_RATE_FIELDS, matchPreset, rateToSlider, SLIDER_MAX, sliderToRate } from './faults'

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

    // Property: float noise from the slider curve does not hide the preset.
    it('tolerates float noise', () => {
        expect(matchPreset({ ...FAULT_PRESETS.lossy, dropRate: FAULT_PRESETS.lossy.dropRate + 1e-12 })).toBe('lossy')
    })

    // Property: the silent switch is independent of the presets.
    it('ignores the silent flag', () => {
        expect(matchPreset({ ...FAULT_PRESETS.clean, silent: true })).toBe('clean')
    })
})

describe('slider curve', () => {
    // Property: the ends of the slider are no faults and every packet.
    it('maps the ends to 0 and 1', () => {
        expect(sliderToRate(0)).toBe(0)
        expect(sliderToRate(SLIDER_MAX)).toBe(1)
    })

    // Property: the realistic range below 1 % gets a large share of the travel, not the first percent of it.
    it('spends a fifth of the travel below 1 %', () => {
        expect(rateToSlider(0.001)).toBeCloseTo(SLIDER_MAX / 10)
        expect(rateToSlider(0.008)).toBeCloseTo(SLIDER_MAX / 5)
    })

    // Property: a rate survives the round trip through a slider position, so typed values keep their place.
    it.each([0, 0.0005, 0.002, 0.05, 0.3, 1])('round-trips %f', rate => {
        expect(sliderToRate(rateToSlider(rate))).toBeCloseTo(rate, 10)
    })

    // Property: out-of-range rates land on the slider ends instead of off the track.
    it('clamps rates outside 0 to 1', () => {
        expect(rateToSlider(-0.5)).toBe(0)
        expect(rateToSlider(2)).toBe(SLIDER_MAX)
    })
})
