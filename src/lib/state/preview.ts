import type { CalibrationEdit } from '../api/types'

/**
 * What an edit changes, so that a newer edit of the same thing can replace an older one that was not sent yet.
 * Edits of different targets never replace each other.
 *
 * @param edit The edit.
 */
export function targetKey(edit: CalibrationEdit): string {
    switch (edit.kind) {
        case 'axis':
        case 'resetAxis':
            // A reset and a change of the same axis are the same target: the newer one wins.
            return `axis:${edit.item}:${edit.side}:${edit.axis}`

        case 'mode':
            return `mode:${edit.item}:${edit.side}`

        case 'lrSync':
            return `lrSync:${edit.item}`

        case 'maxDivergence':
            return `maxDivergence:${edit.item}`

        case 'eye':
            return 'eye'

        case 'global':
            return 'global'

        case 'resetSide':
            return `side:${edit.item}:${edit.side}`

        case 'resetItem':
            return `item:${edit.item}`

        case 'resetCenter':
            return `center:${edit.item}`
    }
}

/**
 * Pending previews, at most one per target. Pushing a target again replaces its older entry, which is
 * what keeps a fast drag from sending more than the latest value once per frame.
 */
export class PreviewQueue<T> {
    #pending = new Map<string, T>()

    /** Number of targets waiting. */
    get size(): number {
        return this.#pending.size
    }

    /**
     * Queue a value for a target, replacing the one that was waiting.
     *
     * @param key The target.
     * @param value What to send for it.
     */
    push(key: string, value: T): void {
        // Re-inserting moves the key to the end, so the order of sending follows the order of the latest pushes.
        this.#pending.delete(key)
        this.#pending.set(key, value)
    }

    /**
     * Forget the waiting value of a target, such as when its final edit is about to be sent.
     *
     * @param key The target.
     */
    cancel(key: string): void {
        this.#pending.delete(key)
    }

    /** Take everything that is waiting, oldest push first, and empty the queue. */
    drain(): T[] {
        const values = [...this.#pending.values()]
        this.#pending.clear()

        return values
    }
}
