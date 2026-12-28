import type { Layout } from '$lib/api/types'

/**
 * The item the bare calibration address opens, so the detail pane is never empty: the one shown last, else the first.
 *
 * @param layout The layout, or null while it is not loaded.
 * @param last The id of the item shown last, if any.
 * @returns The item's id, or undefined when the layout has no items.
 */
export function openingItemId(layout: Layout | null, last: string | null): string | undefined {
    const known = layout?.groups.some(group => group.items.some(item => item.id === last))

    return last !== null && known ? last : firstItemId(layout)
}

/**
 * The first item of the layout.
 *
 * @param layout The layout, or null while it is not loaded.
 * @returns The id of the first item of the first group that has one, or undefined when there is none.
 */
export function firstItemId(layout: Layout | null): string | undefined {
    for (const group of layout?.groups ?? []) {
        if (group.items.length > 0) return group.items[0].id
    }

    return undefined
}
