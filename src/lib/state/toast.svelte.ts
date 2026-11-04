import { INFO_TOAST_MS, pushToast, type Toast } from './toast'

export type { Toast } from './toast'

/** Short-lived messages, such as a failed action. Lasting states stay inline on their page. */
class ToastStore {
    items = $state.raw<Toast[]>([])

    #nextId = 1

    /** Show a message that leaves by itself. */
    info(message: string): void {
        const id = this.#push('info', message)

        setTimeout(() => this.dismiss(id), INFO_TOAST_MS)
    }

    /** Show a failure, which stays until dismissed so it cannot be missed. */
    error(message: string): void {
        this.#push('error', message)
    }

    /** Remove a toast; one that has already left is ignored. */
    dismiss(id: number): void {
        this.items = this.items.filter(item => item.id !== id)
    }

    #push(tone: Toast['tone'], message: string): number {
        const id = this.#nextId++

        this.items = pushToast(this.items, { id, tone, message })

        return id
    }
}

export const toasts = new ToastStore()
