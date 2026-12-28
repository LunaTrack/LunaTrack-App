import { describe, expect, it } from 'vitest'
import capability from '../../src-tauri/capabilities/default.json'
import { GUIDE_IDS, guideIn, readGuide } from './guides'
import { SUPPORTED_LOCALES } from './state/settings'

/** The addresses a document links to. */
const linksOf = (html: string) => [...html.matchAll(/<a href="([^"]*)"/g)].map(match => match[1])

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

describe.each(GUIDE_IDS)('the %s guide', id => {
    const english = guideIn(id, 'en')

    it('has the same parts, points and links in every language', () => {
        // What is only in one language would leave the others without a warning or a download
        const count = (html: string, tag: string) => html.split(`<${tag}>`).length - 1

        for (const locale of SUPPORTED_LOCALES) {
            const { title, html } = guideIn(id, locale)

            expect(title, locale).not.toBe('')
            expect(linksOf(html), locale).toEqual(linksOf(english.html))

            for (const tag of ['h1', 'h2', 'h3', 'li', 'tr', 'pre'])
                expect(count(html, tag), `${tag} in ${locale}`).toBe(count(english.html, tag))
        }

        expect(guideIn(id, 'ko').title).not.toBe(english.title)
    })

    it('leaves no emphasis unread', () => {
        // Markdown does not close bold text between a sign and a letter, as Korean endings make easy to write
        for (const locale of SUPPORTED_LOCALES) expect(guideIn(id, locale).html, locale).not.toContain('**')
    })

    it('links only to what the app may open', () => {
        // An address outside of the capability would do nothing when pressed
        const allowed = capability.permissions.flatMap(permission =>
            typeof permission === 'object' ? permission.allow.map(entry => entry.url) : []
        )

        expect(allowed.length).toBeGreaterThan(0)

        for (const link of linksOf(english.html)) {
            expect(
                allowed.some(url => url.endsWith('/*') && link.startsWith(url.slice(0, -1))),
                link
            ).toBe(true)
        }
    })
})

describe('the safety guide', () => {
    it('claims no compliance with a standard', () => {
        // Nothing has been tested against one, so no text may say so
        for (const locale of SUPPORTED_LOCALES)
            expect(guideIn('safety', locale).html, locale).not.toMatch(/complian|complies|준수/i)
    })
})
