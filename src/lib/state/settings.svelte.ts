import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import { getUiSettings, setUiSettings, toError } from '../api/commands'
import type { AdvancedSnapshot, CameraCrop, UiSettings } from '../api/types'
import { applyLocale } from '../i18n'
import { paletteOf } from '../palettes'
import { clampFontScale, DEFAULT_SETTINGS, normalizeLocale, withMember } from './settings'

/**
 * Give the native window the page's background, which shows at the edges while the window is resized and before
 * the first painted frame. Failing is harmless, since the page covers it.
 */
async function paintWindow(): Promise<void> {
    try {
        const night = getComputedStyle(document.documentElement).getPropertyValue('--night').trim()

        await getCurrentWebviewWindow().setBackgroundColor(night)
    } catch (error) {
        console.warn('could not set the window background', error)
    }
}

/** Display preferences, mirrored from the backend. */
export class SettingsStore {
    value = $state.raw<UiSettings>(DEFAULT_SETTINGS)

    // Plain fields: nothing renders from these.

    // Counts the changes made here, to tell whether an answer of the backend is older than the newest one
    #changes = 0

    // The newest save, done or not; the next one starts after it, so the backend gets the changes in order
    #lastSave: Promise<string | null> = Promise.resolve(null)

    // A save that has not started yet; it sends the settings of the moment it starts
    #waitingSave: Promise<string | null> | null = null

    /**
     * Load the stored settings and apply them to the document.
     *
     * @returns An error message if the call failed; the defaults stay in effect.
     */
    async load(): Promise<string | null> {
        try {
            // What is being saved must be in the answer
            await this.#lastSave

            const changes = this.#changes
            const stored = await getUiSettings()

            // A change made meanwhile is newer than the answer
            if (changes === this.#changes) {
                this.value = stored
                this.apply()
            }

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /**
     * Change some settings, apply them at once and persist them. Saves run one after another, and changes made
     * while one runs share the next.
     *
     * @param patch Fields to change.
     * @returns An error message if saving failed; the change stays applied for this session.
     */
    update(patch: Partial<UiSettings>): Promise<string | null> {
        // Apply the request first so the UI reacts without waiting for the disk.
        this.value = { ...this.value, ...patch }
        this.apply()
        this.#changes += 1

        if (this.#waitingSave) return this.#waitingSave

        const save = this.#lastSave.then(() => this.#save())

        this.#waitingSave = save
        this.#lastSave = save

        return save
    }

    /** Send the settings of this moment. It never throws, so the save after it always runs. */
    async #save(): Promise<string | null> {
        this.#waitingSave = null

        const changes = this.#changes

        try {
            const stored = await setUiSettings(this.value)

            // The backend answers with the normalized value, which is the one to keep unless it has changed since.
            if (changes === this.#changes) {
                this.value = stored
                this.apply()
            }

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /**
     * Change the part of one camera's frame that the Tracking page and the models show.
     *
     * @param camera Camera 0 to 2.
     * @param patch Fields to change.
     * @returns An error message if saving failed; the change stays applied for this session.
     */
    setCameraCrop(camera: number, patch: Partial<CameraCrop>): Promise<string | null> {
        const cameraCrops = this.value.cameraCrops.map((crop, index) => (index === camera ? { ...crop, ...patch } : crop))

        return this.update({ cameraCrops })
    }

    /**
     * The remembered size of a resizable pane.
     *
     * @param id The pane's id.
     * @param fallback The size to use when none is remembered.
     */
    paneSize(id: string, fallback: number): number {
        return this.value.paneSizes[id] ?? fallback
    }

    /**
     * Remember the size of a resizable pane.
     *
     * @param id The pane's id.
     * @param size The size in pixels.
     * @returns An error message if saving failed; the change stays applied for this session.
     */
    setPaneSize(id: string, size: number): Promise<string | null> {
        return this.update({ paneSizes: { ...this.value.paneSizes, [id]: size } })
    }

    /** Whether a calibration item's Simple/Advanced switch was left on Advanced. */
    isAdvanced(item: string): boolean {
        return this.value.advancedItems.includes(item)
    }

    /**
     * Remember a calibration item's Simple/Advanced switch.
     *
     * @param item The item's id.
     * @param advanced Whether the item is now on Advanced.
     * @param snapshot What Advanced held, for an item going back to Simple. Coming back to Advanced ends it.
     * @returns An error message if saving failed; the change stays applied for this session.
     */
    setAdvanced(item: string, advanced: boolean, snapshot?: AdvancedSnapshot): Promise<string | null> {
        const { [item]: _old, ...advancedSnapshots } = this.value.advancedSnapshots

        return this.update({
            advancedItems: withMember(this.value.advancedItems, item, advanced),
            advancedSnapshots: snapshot ? { ...advancedSnapshots, [item]: snapshot } : advancedSnapshots
        })
    }

    /** Whether a group of the calibration list was left collapsed. */
    isGroupCollapsed(group: string): boolean {
        return this.value.collapsedGroups.includes(group)
    }

    /**
     * Remember whether a group of the calibration list is collapsed.
     *
     * @param group The group's id.
     * @param collapsed Whether it is now collapsed.
     * @returns An error message if saving failed; the change stays applied for this session.
     */
    setGroupCollapsed(group: string, collapsed: boolean): Promise<string | null> {
        return this.update({ collapsedGroups: withMember(this.value.collapsedGroups, group, collapsed) })
    }

    /** Push the current settings into the document: font scale, palette, motion, language. */
    apply(): void {
        const root = document.documentElement
        const locale = normalizeLocale(this.value.locale)
        const palette = paletteOf(this.value.palette).id

        root.style.setProperty('--font-scale', String(clampFontScale(this.value.fontScale)))
        root.toggleAttribute('data-reduce-motion', this.value.reduceMotion)
        root.lang = locale

        applyLocale(locale)

        // Every settings change comes through here, and most leave the palette alone
        if (root.dataset.palette !== palette) {
            root.dataset.palette = palette
            void paintWindow()
        }
    }
}

export const settings = new SettingsStore()
