import { getUiSettings, setUiSettings, toError } from '../api/commands'
import type { AdvancedSnapshot, CameraCrop, UiSettings } from '../api/types'
import { applyLocale } from '../i18n'
import { clampFontScale, DEFAULT_SETTINGS, normalizeLocale, withMember } from './settings'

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
