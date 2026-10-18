import { toError } from '../api/commands'

/** Tracks one asynchronous user action: whether it is running and the error from its last run. */
export class Action {
    pending = $state(false)
    error = $state<string | null>(null)

    /**
     * Run `fn`, never throwing. Overlapping runs are refused.
     *
     * @param fn The operation.
     * @returns Its result, or undefined if it failed or was refused.
     */
    async run<T>(fn: () => Promise<T>): Promise<T | undefined> {
        if (this.pending) return undefined

        this.pending = true
        this.error = null

        try {
            return await fn()
        } catch (error) {
            this.error = toError(error).message

            return undefined
        } finally {
            this.pending = false
        }
    }
}
