/**
 * Join names into a sentence part such as "A, B and C", with the conjunction of the locale.
 *
 * @param items The names.
 * @param locale A BCP 47 language tag.
 */
export function listText(items: string[], locale: string): string {
    return new Intl.ListFormat(locale, { style: 'long', type: 'conjunction' }).format(items)
}
