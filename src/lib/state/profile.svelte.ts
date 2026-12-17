import { getCaptureProfile, saveCaptureProfile, setCaptureAutoSave, syncCaptureProfile, toError } from '../api/commands'
import type { ProfileView } from '../api/types'
import { config } from './config.svelte'
import { settings } from './settings.svelte'

/**
 * The capture settings this PC keeps for the connected device: whether they are in effect, and how the device's own
 * saved copy compares. The backend pushes them on every connection; this store follows it.
 */
class ProfileStore {
    value = $state.raw<ProfileView | null>(null)

    /** The last failure of an action here; the push's own failure is in `value.error`. */
    error = $state<string | null>(null)

    /** Fetch the state once; the `capture-profile` event keeps it current afterwards. */
    async load(): Promise<void> {
        try {
            this.adopt(await getCaptureProfile())
        } catch {
            // The next event brings it.
        }
    }

    /**
     * Take a new state. Once a push ends, the device's values and the device's crops are new to the forms.
     *
     * @param next The state from the backend.
     */
    adopt(next: ProfileView): void {
        const pushed = next.sync === 'synced' && this.value?.sync !== 'synced'

        this.value = next

        if (pushed) {
            config.capture.markStale()
            config.capture.reloadIfShown()
            void settings.load()
        }
    }

    /** Save the settings in effect on the device. */
    async save(): Promise<void> {
        await this.run(saveCaptureProfile)
    }

    /**
     * Turn saving on the device by itself on or off.
     *
     * @param enabled Whether it saves by itself.
     */
    async setAutoSave(enabled: boolean): Promise<void> {
        await this.run(() => setCaptureAutoSave(enabled))
    }

    /** Send this PC's settings to the device again. */
    async retry(): Promise<void> {
        await this.run(syncCaptureProfile)
    }

    private async run(action: () => Promise<ProfileView>): Promise<void> {
        this.error = null

        try {
            // Immediate values still on their way must be in effect before a save reads them.
            await config.capture.settled()
            this.adopt(await action())
        } catch (error) {
            this.error = toError(error).message
        }
    }
}

/** The capture profile of the connected device. */
export const profile = new ProfileStore()
