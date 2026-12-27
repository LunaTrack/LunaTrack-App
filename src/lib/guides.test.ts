import { describe, expect, it } from 'vitest'
import { readGuide, safetyNotice } from './guides'
import { SUPPORTED_LOCALES } from './state/settings'

describe('readGuide', () => {
    it('takes the title out of the document, which the dialog shows by itself', () => {
        const guide = readGuide('# A title\n\nSome **words**.\n\n## A part\n')

        expect(guide.title).toBe('A title')
        expect(guide.html).toContain('<strong>words</strong>')
        expect(guide.html).toContain('<h2>A part</h2>')
        expect(guide.html).not.toContain('<h1')
    })

    it('also reads a file that was checked out with Windows line ends', () => {
        expect(readGuide('# A title\r\n\r\nText\r\n').title).toBe('A title')
    })
})

describe('safetyNotice', () => {
    const count = (html: string, tag: string) => html.split(`<${tag}>`).length - 1

    it('has the same parts and points in every language', () => {
        // A point that is only in one language would leave the others without a warning
        const english = safetyNotice('en')

        for (const locale of SUPPORTED_LOCALES) {
            const { title, html } = safetyNotice(locale)

            expect(title, locale).not.toBe('')
            expect(count(html, 'h2'), locale).toBe(count(english.html, 'h2'))
            expect(count(html, 'li'), locale).toBe(count(english.html, 'li'))
        }

        expect(safetyNotice('ko').title).not.toBe(english.title)
    })

    it('claims no compliance with a standard', () => {
        // Nothing has been tested against one, so no text may say so
        for (const locale of SUPPORTED_LOCALES) expect(safetyNotice(locale).html, locale).not.toMatch(/complian|complies|준수/i)
    })
})
