import type { Layout } from '$lib/api/types'

/**
 * The first item of the layout, which the bare calibration address opens so the detail pane is never empty.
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
