import type { CameraViewSettings, UiSettings } from '../api/types'

/** Allowed font scale; mirrors `FONT_SCALE_RANGE` in src-tauri/src/settings.rs. */
export const FONT_SCALE_RANGE = { min: 0.85, max: 1.3 } as const

/** Languages with messages; the first is the fallback. Mirrors `SUPPORTED_LOCALES` in the backend. */
export const SUPPORTED_LOCALES = ['en', 'ko'] as const

/** Allowed rotation of a camera view. */
export const ROTATION_RANGE = { min: 0, max: 359 } as const

/** Allowed zoom of a camera view; mirrors `VIEW_ZOOM_RANGE` in the backend. */
export const ZOOM_RANGE = { min: 25, max: 400 } as const

const DEFAULT_VIEW: CameraViewSettings = { rotationDeg: 0, zoomPercent: 100, padColor: '#000000' }

/** Settings used before the backend answers. */
export const DEFAULT_SETTINGS: UiSettings = {
    fontScale: 1,
    locale: 'en',
    reduceMotion: false,
    developerMode: false,
    cameraViews: [DEFAULT_VIEW, DEFAULT_VIEW, DEFAULT_VIEW],
    paneSizes: {},
    advancedItems: [],
    advancedSnapshots: {},
    collapsedGroups: []
}

/**
 * Force a font scale into its allowed range.
 *
 * @param scale Requested scale.
 * @returns The scale clamped to the range; the default for NaN or infinity.
 */
export function clampFontScale(scale: number): number {
    if (!Number.isFinite(scale)) return DEFAULT_SETTINGS.fontScale

    return Math.min(FONT_SCALE_RANGE.max, Math.max(FONT_SCALE_RANGE.min, scale))
}

/**
 * Map a locale tag to a supported one.
 *
 * @param locale Requested locale.
 * @returns The locale itself if supported, otherwise the fallback.
 */
export function normalizeLocale(locale: string): string {
    return SUPPORTED_LOCALES.find(supported => supported === locale) ?? SUPPORTED_LOCALES[0]
}

/**
 * Add or remove an item from the items left on Advanced.
 *
 * @param items The current list.
 * @param item The item's id.
 * @param advanced Whether the item is now on Advanced.
 * @returns The list with the item present or absent exactly once.
 */
export function withMember(items: readonly string[], item: string, advanced: boolean): string[] {
    const others = items.filter(other => other !== item)

    return advanced ? [...others, item] : others
}
