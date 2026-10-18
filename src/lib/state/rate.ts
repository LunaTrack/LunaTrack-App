/** Counts events and reports a rate per second over successive windows. */
export class RateMeter {
    #count = 0
    #windowStart: number

    /** @param now Start time in ms. */
    constructor(now: number) {
        this.#windowStart = now
    }

    /** Record one event. */
    tick(): void {
        this.#count += 1
    }

    /**
     * Close the current window and start a new one.
     *
     * @param now Current time in ms.
     * @returns Events per second over the closed window (0 for an empty or zero-length window).
     */
    sample(now: number): number {
        const elapsed = now - this.#windowStart
        const rate = elapsed > 0 ? (this.#count * 1000) / elapsed : 0

        this.#count = 0
        this.#windowStart = now

        return rate
    }
}
