import { FRAME_SIDE } from '../api/frames'
import type { CameraCrop, UiSettings } from '../api/types'
import { PALETTES } from '../palettes'

/** Allowed font scale; mirrors `FONT_SCALE_RANGE` in src-tauri/src/settings.rs. */
export const FONT_SCALE_RANGE = { min: 0.85, max: 1.3 } as const

/** Languages with messages; the first is the fallback. Mirrors `SUPPORTED_LOCALES` in the backend. */
export const SUPPORTED_LOCALES = ['en', 'ko'] as const

/** Allowed width and height of a camera crop; mirrors `CROP_SIDE_RANGE` in the backend. */
export const CROP_SIDE_RANGE = { min: 16, max: 448 } as const

/** The whole frame, as it is. */
export const FULL_CROP: CameraCrop = {
    centerX: FRAME_SIDE / 2,
    centerY: FRAME_SIDE / 2,
    width: FRAME_SIDE,
    height: FRAME_SIDE,
    angleDeg: 0
}

/**
 * What each camera starts with: the whole frame, turned upright, since the cameras sit on their side in the headset. Mirrors
 * `DEFAULT_CROP_ANGLES` in the backend.
 */
export const DEFAULT_CROPS: readonly CameraCrop[] = [90, -90, 90].map(angleDeg => ({ ...FULL_CROP, angleDeg }))

/** Settings used before the backend answers. */
export const DEFAULT_SETTINGS: UiSettings = {
    fontScale: 1,
    locale: 'en',
    palette: PALETTES[0].id,
    reduceMotion: false,
    developerMode: false,
    saveGazeRuns: false,
    cameraCrops: [...DEFAULT_CROPS],
    showLandmarks: true,
    paneSizes: {},
    advancedItems: [],
    advancedSnapshots: {},
    collapsedGroups: [],
    tutorial: 'new',
    tutorialStep: '',
    tutorialMarks: {},
    safetyNotice: 0,
    checkUpdates: true,
    updatePopup: true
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
