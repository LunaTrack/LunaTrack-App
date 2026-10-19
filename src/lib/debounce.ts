/** A function whose calls are postponed until they stop coming. */
export interface Debounced<A extends unknown[]> {
    (...args: A): void

    /** Run the pending call now, if there is one. */
    flush(): void

    /** Drop the pending call. */
    cancel(): void
}

/**
 * Collapse a burst of calls into one call with the latest arguments, `waitMs` after the last of them.
 *
 * @param fn The function to run.
 * @param waitMs Quiet time before it runs.
 */
export function debounce<A extends unknown[]>(fn: (...args: A) => void, waitMs: number): Debounced<A> {
    let timer: ReturnType<typeof setTimeout> | undefined
    let pending: A | undefined

    const flush = () => {
        clearTimeout(timer)
        timer = undefined

        if (pending === undefined) return

        const args = pending
        pending = undefined
        fn(...args)
    }

    const debounced = (...args: A) => {
        pending = args
        clearTimeout(timer)
        timer = setTimeout(flush, waitMs)
    }

    debounced.flush = flush
    debounced.cancel = () => {
        clearTimeout(timer)
        timer = undefined
        pending = undefined
    }

    return debounced
}
