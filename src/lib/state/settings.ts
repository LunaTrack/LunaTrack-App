import type { UiSettings } from '../api/types'

/** Allowed font scale; mirrors `FONT_SCALE_RANGE` in src-tauri/src/settings.rs. */
export const FONT_SCALE_RANGE = { min: 0.85, max: 1.3 } as const

/** Languages with messages; the first is the fallback. Mirrors `SUPPORTED_LOCALES` in the backend. */
export const SUPPORTED_LOCALES = ['en', 'ko'] as const

/** Settings used before the backend answers. */
export const DEFAULT_SETTINGS: UiSettings = { fontScale: 1, locale: 'en', reduceMotion: false }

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
