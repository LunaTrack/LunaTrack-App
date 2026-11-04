import { describe, expect, it } from 'vitest'
import { selectionOf, targetKeyOf } from './targets'

describe('targets', () => {
    it('maps every selection to its key and back', () => {
        for (const selected of [0, 1, 2, null]) {
            expect(selectionOf(targetKeyOf(selected))).toBe(selected)
        }
    })

    it('reads Global and anything unknown as no camera', () => {
        expect(selectionOf('all')).toBeNull()
        expect(selectionOf('nonsense')).toBeNull()
    })
})
