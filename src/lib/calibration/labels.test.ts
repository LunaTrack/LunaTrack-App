import { describe, expect, it } from 'vitest'
import { m } from '$lib/paraglide/messages'
import { layoutLabel } from './labels'

describe('layoutLabel', () => {
    it('resolves a known message key to its text', () => {
        // Layout files name things by key so that the UI can be translated.
        expect(layoutLabel('calib_item_gaze')).toBe(m.calib_item_gaze())
        expect(layoutLabel('calib_item_gaze')).toBe('Gaze position')
    })

    it('returns text that is not a message key unchanged', () => {
        // A hand-edited layout may use plain words, which must still be shown.
        expect(layoutLabel('Brow raise')).toBe('Brow raise')
        expect(layoutLabel('no_such_key')).toBe('no_such_key')
    })

    it('does not treat object prototype members as messages', () => {
        // A label such as "constructor" must not call a built-in.
        expect(layoutLabel('constructor')).toBe('constructor')
        expect(layoutLabel('toString')).toBe('toString')
    })
})
