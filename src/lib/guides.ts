import { marked } from 'marked'
import modelsEn from '../../docs/guide/models.md?raw'
import modelsKo from '../../docs/guide/models.ko.md?raw'
import vrcftEn from '../../docs/guide/vrcfacetracking.md?raw'
import vrcftKo from '../../docs/guide/vrcfacetracking.ko.md?raw'
import safetyEn from '../../SAFETY.md?raw'
import safetyKo from '../../SAFETY.ko.md?raw'
import { normalizeLocale } from './state/settings'

/**
 * Version of the safety notice. Raise it when SAFETY.md says something new that everybody has to read, and the app asks
 * for a confirmation once more.
 */
export const SAFETY_NOTICE_VERSION = 1

/** A document of this repository that the app shows as it is. */
export type GuideId = 'safety' | 'models' | 'vrcft'

/** Its content. */
export interface Guide {
    title: string
    /** The rest of the document, as HTML. */
    html: string
}

/** The documents by language; the ids of those are the ones of SUPPORTED_LOCALES. */
const GUIDES: Record<GuideId, Record<ReturnType<typeof normalizeLocale>, string>> = {
    safety: { en: safetyEn, ko: safetyKo },
    models: { en: modelsEn, ko: modelsKo },
    vrcft: { en: vrcftEn, ko: vrcftKo }
}

export const GUIDE_IDS = Object.keys(GUIDES) as GuideId[]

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
 * Read one of the documents.
 *
 * @param id Which one.
 * @param locale Language of the UI.
 */
export function guideIn(id: GuideId, locale: string): Guide {
    return readGuide(GUIDES[id][normalizeLocale(locale)])
}
