import { describe, expect, it } from 'vitest'
import { DEFAULT_SECTION, isSection, SECTIONS } from './sections'

describe('isSection', () => {
    // Property: every listed section is reachable and anything else is not, so the route can redirect unknown slugs.
    it('accepts the listed slugs only', () => {
        for (const section of SECTIONS) expect(isSection(section.slug)).toBe(true)

        expect(isSection('nope')).toBe(false)
        expect(isSection('')).toBe(false)
    })

    // Property: the fallback is itself a section, or the redirect would loop.
    it('has a default that is a section', () => {
        expect(isSection(DEFAULT_SECTION)).toBe(true)
    })
})
