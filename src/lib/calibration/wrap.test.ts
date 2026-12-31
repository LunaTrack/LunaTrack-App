import { describe, expect, it } from 'vitest'
import { wrapText } from './wrap'

/** One unit per character. */
const measure = (line: string) => line.length

describe('wrapText', () => {
    it('keeps every word in order on lines that fit', () => {
        const text = 'Look straight ahead with relaxed eyes until you hear the beep.'
        const lines = wrapText(text, 24, measure)

        expect(lines.join(' ')).toBe(text)
        for (const line of lines) expect(line.length).toBeLessThanOrEqual(24)
    })

    it('spreads the words evenly without needing more lines', () => {
        // Filling greedily would leave "dd" alone on the second line.
        expect(wrapText('aa bb cc dd', 8, measure)).toEqual(['aa bb', 'cc dd'])
    })

    it('gives a word wider than a line its own line', () => {
        expect(wrapText('a veryverylongword b', 6, measure)).toEqual(['a', 'veryverylongword', 'b'])
    })

    it('has no line for an empty text', () => {
        expect(wrapText('  ', 10, measure)).toEqual([])
    })
})
