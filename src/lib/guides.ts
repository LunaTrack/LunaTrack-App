import { marked } from 'marked'
import safetyEn from '../../SAFETY.md?raw'
import safetyKo from '../../SAFETY.ko.md?raw'
import { normalizeLocale } from './state/settings'

/**
 * Version of the safety notice. Raise it when SAFETY.md says something new that everybody has to read, and the app asks
 * for a confirmation once more.
 */
export const SAFETY_NOTICE_VERSION = 1

/** A document of this repository that the app shows as it is. */
export interface Guide {
    title: string
    /** The rest of the document, as HTML. */
    html: string
}

/** The safety notice by language; the ids are those of SUPPORTED_LOCALES. */
const SAFETY: Record<ReturnType<typeof normalizeLocale>, string> = { en: safetyEn, ko: safetyKo }

/**
 * Turn a Markdown document into what a dialog shows. Only for files that ship with the app, since the HTML is not cleaned.
 *
 * @param markdown A document that starts with its title.
 */
export function readGuide(markdown: string): Guide {
    const [, title = '', body = markdown] = /^# (.+)\r?\n([\s\S]*)$/.exec(markdown) ?? []

    return { title, html: marked.parse(body, { async: false }) }
}

/**
 * Read the safety notice.
 *
 * @param locale Language of the UI.
 */
export function safetyNotice(locale: string): Guide {
    return readGuide(SAFETY[normalizeLocale(locale)])
}
