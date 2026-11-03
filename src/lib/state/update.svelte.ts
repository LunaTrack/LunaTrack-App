import { cancelUpdate, chooseFirmware, startUpdate, toError } from '../api/commands'
import type { FirmwareFile, UpdatePhase } from '../api/types'
import { updateActive } from './update'

/** The firmware update. It lives outside the page, since the update goes on when the page changes. */
class UpdateStore {
    file = $state.raw<FirmwareFile | null>(null)
    phase = $state.raw<UpdatePhase | null>(null)

    /** Why choosing a file failed. */
    fileError = $state<string | null>(null)

    /** Whether the file dialog is open. */
    choosing = $state(false)

    get active(): boolean {
        return updateActive(this.phase)
    }

    /** Let the user pick a file. Cancelling the dialog keeps the one chosen before. */
    async choose(): Promise<void> {
        this.choosing = true
        this.fileError = null

        try {
            this.file = (await chooseFirmware()) ?? this.file
        } catch (error) {
            this.fileError = toError(error).message
        } finally {
            this.choosing = false
        }
    }

    /** Update to the chosen file. */
    async start(): Promise<void> {
        if (this.active) return

        // The page shows progress at once, and the backend has the same first phase.
        this.phase = { kind: 'sending' }

        try {
            await startUpdate(phase => (this.phase = phase))
        } catch (error) {
            this.phase = { kind: 'failed', error: null, reason: null, text: toError(error).message }
        }
    }

    /** Ask the backend to cancel; the final phase comes back like any other. */
    async cancel(): Promise<void> {
        try {
            await cancelUpdate()
        } catch (error) {
            console.warn('could not cancel the update', error)
        }
    }

    /** Forget the last outcome. */
    dismiss(): void {
        if (!this.active) this.phase = null
    }
}

/** The firmware update, one at a time. */
export const update = new UpdateStore()
