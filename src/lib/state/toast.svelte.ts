import { INFO_TOAST_MS, pushToast, type Toast } from './toast'

export type { Toast } from './toast'

/** Short-lived messages, such as a failed action. Lasting states stay inline on their page. */
class ToastStore {
    items = $state.raw<Toast[]>([])

    #nextId = 1

    // When each info toast leaves; a held one has none
    #timers = new Map<number, ReturnType<typeof setTimeout>>()

    /** Show a message that leaves by itself. */
    info(message: string): void {
        this.release(this.#push('info', message))
    }

    /** Show a failure, which stays until dismissed so it cannot be missed. */
    error(message: string): void {
        this.#push('error', message)
    }

    /** Remove a toast; one that has already left is ignored. */
    dismiss(id: number): void {
        this.hold(id)

        this.items = this.items.filter(item => item.id !== id)
    }

    /** Keep a toast for now, as while the pointer is on it and it is being read. */
    hold(id: number): void {
        clearTimeout(this.#timers.get(id))
        this.#timers.delete(id)
    }

    /** Let a held toast leave again, after its full time. An error stays whatever happens. */
    release(id: number): void {
        this.hold(id)

        if (this.items.find(item => item.id === id)?.tone !== 'info') return

        this.#timers.set(
            id,
            setTimeout(() => this.dismiss(id), INFO_TOAST_MS)
        )
    }

    #push(tone: Toast['tone'], message: string): number {
        const id = this.#nextId++

        this.items = pushToast(this.items, { id, tone, message })

        return id
    }
}

export const toasts = new ToastStore()
