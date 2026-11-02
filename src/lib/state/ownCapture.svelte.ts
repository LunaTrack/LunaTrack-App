import { startCapture, stopCapture, toError } from '../api/commands'

/** Capture a popup started for its preview, which it stops again and leaves alone otherwise. */
export class OwnCapture {
    /** Whether this owner started the capture that runs. */
    started = $state(false)

    /** Whether a start or stop is on its way. */
    pending = $state(false)

    /** Why the last start or stop failed. */
    error = $state<string | null>(null)

    // Plain: a stop waits for it, so closing during a start cannot leave capture running.
    private starting: Promise<void> | null = null

    /** Start capture for this owner. A failure stays in `error`. */
    start(): Promise<void> {
        this.starting = this.runStart()

        return this.starting
    }

    private async runStart(): Promise<void> {
        this.pending = true
        this.error = null

        try {
            await startCapture()
            this.started = true
        } catch (error) {
            this.error = toError(error).message
        } finally {
            this.pending = false
        }
    }

    /**
     * Stop capture if this owner started it. Only that decides, since the session state may not have caught up with the
     * start yet.
     *
     * @returns The failure, or null.
     */
    async stop(): Promise<string | null> {
        await this.starting

        if (!this.started) return null

        this.pending = true

        try {
            await stopCapture()
            this.started = false
            this.error = null

            return null
        } catch (error) {
            this.error = toError(error).message

            return this.error
        } finally {
            this.pending = false
        }
    }
}
