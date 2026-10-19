import { describe, expect, it } from 'vitest'
import { clampFontScale, normalizeLocale } from './settings'

describe('clampFontScale', () => {
    it('keeps in-range values and clamps the rest to the bounds', () => {
        // The UI must never render text outside the range the backend would accept.
        expect(clampFontScale(1.1)).toBe(1.1)
        expect(clampFontScale(0.2)).toBe(0.85)
        expect(clampFontScale(4)).toBe(1.3)
    })

    it('falls back to the default for non-finite input', () => {
        // NaN passes through Math.min/max, so it needs its own guard.
        expect(clampFontScale(Number.NaN)).toBe(1)
        expect(clampFontScale(Number.POSITIVE_INFINITY)).toBe(1)
    })
})

describe('normalizeLocale', () => {
    it('keeps supported locales and falls back to English otherwise', () => {
        // An unknown tag must never reach the message runtime.
        expect(normalizeLocale('ko')).toBe('ko')
        expect(normalizeLocale('fr')).toBe('en')
    })
})
