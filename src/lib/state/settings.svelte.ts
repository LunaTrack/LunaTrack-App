import { getUiSettings, setUiSettings, toError } from '../api/commands'
import type { UiSettings } from '../api/types'
import { applyLocale } from '../i18n'
import { clampFontScale, DEFAULT_SETTINGS, normalizeLocale } from './settings'

/** Display preferences, mirrored from the backend. */
class SettingsStore {
    value = $state.raw<UiSettings>(DEFAULT_SETTINGS)

    /**
     * Load the stored settings and apply them to the document.
     *
     * @returns An error message if the call failed; the defaults stay in effect.
     */
    async load(): Promise<string | null> {
        try {
            this.value = await getUiSettings()
            this.apply()

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /**
     * Apply some settings to the document without saving them, for live feedback while a control is dragged.
     *
     * @param patch Fields to change.
     */
    preview(patch: Partial<UiSettings>): void {
        this.value = { ...this.value, ...patch }
        this.apply()
    }

    /**
     * Change some settings, apply them at once and persist them.
     *
     * @param patch Fields to change.
     * @returns An error message if saving failed; the change stays applied for this session.
     */
    async update(patch: Partial<UiSettings>): Promise<string | null> {
        // Apply the request first so the UI reacts without waiting for the disk.
        this.value = { ...this.value, ...patch }
        this.apply()

        try {
            // The backend answers with the normalized value, which is the one to keep.
            this.value = await setUiSettings(this.value)
            this.apply()

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /** Push the current settings into the document: font scale, motion, language. */
    apply(): void {
        const root = document.documentElement
        const locale = normalizeLocale(this.value.locale)

        root.style.setProperty('--font-scale', String(clampFontScale(this.value.fontScale)))
        root.toggleAttribute('data-reduce-motion', this.value.reduceMotion)
        root.lang = locale

        applyLocale(locale)
    }
}

export const settings = new SettingsStore()
