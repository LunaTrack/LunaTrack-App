import { toError } from '../api/commands'
import { toasts } from './toast.svelte'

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

    /**
     * Run `fn` like `run`, and show a failure as a toast: for failures that are news only for a moment.
     *
     * @param fn The operation.
     * @returns Its result, or undefined if it failed or was refused.
     */
    async runToast<T>(fn: () => Promise<T>): Promise<T | undefined> {
        const result = await this.run(fn)

        if (this.error !== null) toasts.error(this.error)

        return result
    }
}
