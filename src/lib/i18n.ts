import { baseLocale, defineCustomClientStrategy, isLocale, setLocale } from '$lib/paraglide/runtime'

/** Locale chosen by the UI settings; `undefined` until the first `applyLocale`, so the base locale applies. */
let current: string | undefined

// The locale lives in our settings, not in a cookie or URL, so the strategy only mirrors `current`.
defineCustomClientStrategy('custom-uiSettings', {
    getLocale: () => current,
    setLocale: (locale: string) => {
        current = locale
    }
})

/**
 * Switch the message language. Unsupported locales fall back to the base locale.
 *
 * Messages are plain functions, so callers must re-render (for example with a keyed block) to show the change.
 *
 * @param locale Locale tag from the UI settings.
 */
export function applyLocale(locale: string) {
    // `reload: false` keeps the running app (and its camera stream) alive instead of reloading the document.
    setLocale(isLocale(locale) ? locale : baseLocale, { reload: false })
}
