import { describe, expect, it } from 'vitest'
import { listText } from './list'

describe('listText', () => {
    it('joins with the conjunction of the locale', () => {
        // Item tiles summarise sides and axes as a sentence, so the joiner must follow the language.
        expect(listText(['Horizontal', 'Vertical'], 'en')).toBe('Horizontal and Vertical')
        expect(listText(['A', 'B', 'C'], 'en')).toBe('A, B, and C')
        expect(listText(['Solo'], 'en')).toBe('Solo')
    })
})
