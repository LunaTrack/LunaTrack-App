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

    // Property: the device-side sections moved to Devices, so their old addresses are unknown and fall back to the default.
    it('rejects the sections that moved to Devices', () => {
        for (const slug of ['connection', 'device', 'update']) expect(isSection(slug)).toBe(false)
    })

    // Property: Settings holds the app-level sections only, in the order the list shows them.
    it('lists general, appearance, calibration, tracking, developer and about', () => {
        expect(SECTIONS.map(section => section.slug)).toEqual([
            'general',
            'appearance',
            'calibration',
            'tracking',
            'developer',
            'about'
        ])
    })
})
