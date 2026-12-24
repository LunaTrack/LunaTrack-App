import { getCaptureProfile, saveCaptureProfile, setCaptureAutoSave, syncCaptureProfile, toError } from '../api/commands'
import type { ProfileView } from '../api/types'
import { m } from '../paraglide/messages'
import { config } from './config.svelte'
import { settings } from './settings.svelte'
import { toasts } from './toast.svelte'

/**
 * The capture settings this PC keeps for the connected device: whether they are in effect, and how the device's own
 * saved copy compares. The backend pushes them on every connection; this store follows it.
 */
class ProfileStore {
    value = $state.raw<ProfileView | null>(null)

    /** The last failure of a save or a retry; the push's own failure is in `value.error`. */
    error = $state<string | null>(null)

    /** Whether a save on the device is running. */
    get saving(): boolean {
        return this.value?.saving === true
    }

    /**
     * Whether a save on the device can start. Also when its copy is the same as far as this PC knows: a factory reset or
     * another PC may have changed it since.
     */
    get canSave(): boolean {
        return this.value?.sync === 'synced' && !this.saving
    }

    /** Fetch the state once; the `capture-profile` event keeps it current afterwards. */
    async load(): Promise<void> {
        try {
            this.adopt(await getCaptureProfile())
        } catch {
            // The next event brings it.
        }
    }

    /**
     * Take a new state. Once a push ends, the device's crops are new to the forms, and after one that worked the values.
     *
     * @param next The state from the backend.
     */
    adopt(next: ProfileView): void {
        const changed = next.sync !== this.value?.sync

        this.value = next

        if (changed && next.sync === 'synced') {
            config.capture.markStale()
            config.capture.reloadIfShown()
        }

        if (changed && (next.sync === 'synced' || next.sync === 'failed')) void settings.load()
    }

    /** Save the settings in effect on the device. */
    async save(): Promise<void> {
        this.error = null
        this.error = await this.run(saveCaptureProfile)

        if (this.error === null) toasts.info(m.profile_saved())
    }

    /**
     * Turn saving on the device by itself on or off. A failure is a toast: the switch is not on the page of `error`.
     *
     * @param enabled Whether it saves by itself.
     */
    async setAutoSave(enabled: boolean): Promise<void> {
        const failure = await this.run(() => setCaptureAutoSave(enabled))

        if (failure !== null) toasts.error(failure)
    }

    /** Send this PC's settings to the device again. */
    async retry(): Promise<void> {
        this.error = null
        this.error = await this.run(syncCaptureProfile)
    }

    /** Run an action and take the state it answers with. Returns why it failed, or null. */
    private async run(action: () => Promise<ProfileView>): Promise<string | null> {
        try {
            // Immediate values still on their way must be in effect before a save reads them.
            await config.capture.settled()
            this.adopt(await action())

            return null
        } catch (error) {
            return toError(error).message
        }
    }
}

/** The capture profile of the connected device. */
export const profile = new ProfileStore()
