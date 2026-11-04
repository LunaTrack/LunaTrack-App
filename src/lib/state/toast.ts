/** One short message at the corner of the window. */
export interface Toast {
    id: number
    tone: 'info' | 'error'
    message: string
}

/** Most toasts shown at once; older ones leave first. */
export const MAX_TOASTS = 4

/** How long an info toast stays, in ms. Errors stay until dismissed. */
export const INFO_TOAST_MS = 5000

/**
 * Add a toast to the stack.
 *
 * @param items The current stack, oldest first.
 * @param toast The new toast.
 * @returns The new stack. A repeat of a showing message replaces it, so a retried action does not pile up.
 */
export function pushToast(items: readonly Toast[], toast: Toast): Toast[] {
    const others = items.filter(item => item.tone !== toast.tone || item.message !== toast.message)

    return [...others, toast].slice(-MAX_TOASTS)
}
