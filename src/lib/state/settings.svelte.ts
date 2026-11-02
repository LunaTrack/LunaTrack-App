import { getUiSettings, setUiSettings, toError } from '../api/commands'
import type { CameraViewSettings, UiSettings } from '../api/types'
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

    /**
     * Change how one camera is shown.
     *
     * @param camera Camera 0 to 2.
     * @param patch Fields to change.
     * @returns An error message if saving failed; the change stays applied for this session.
     */
    setCameraView(camera: number, patch: Partial<CameraViewSettings>): Promise<string | null> {
        const cameraViews = this.value.cameraViews.map((view, index) => (index === camera ? { ...view, ...patch } : view))

        return this.update({ cameraViews })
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
