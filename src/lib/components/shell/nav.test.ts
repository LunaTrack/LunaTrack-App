import { describe, expect, it } from 'vitest'
import { isActive, navItemFor } from './nav'

describe('isActive', () => {
    // Property: a section page keeps its parent tab lit.
    it('matches the item itself and anything below it', () => {
        expect(isActive('/settings', '/settings')).toBe(true)
        expect(isActive('/settings/appearance', '/settings')).toBe(true)
    })

    // Property: matching is by path segment, not by string prefix.
    it('does not match a sibling that merely shares the prefix', () => {
        expect(isActive('/settings-old', '/settings')).toBe(false)
        expect(isActive('/devices', '/settings')).toBe(false)
    })
})

describe('navItemFor', () => {
    // Property: every top-level path maps to exactly its own item; unknown paths map to none.
    it('finds the owner of a path', () => {
        expect(navItemFor('/calibration')?.href).toBe('/calibration')
        expect(navItemFor('/settings/language')?.href).toBe('/settings')
        expect(navItemFor('/nowhere')).toBeUndefined()
    })
})
