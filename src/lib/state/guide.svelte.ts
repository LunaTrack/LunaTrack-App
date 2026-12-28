import type { GuideId } from '../guides'

/** The document that is open to read, from wherever its button is. */
class GuideStore {
    /** Null while none is open. */
    id = $state<GuideId | null>(null)

    open(id: GuideId): void {
        this.id = id
    }

    close(): void {
        this.id = null
    }
}

export const guide = new GuideStore()
