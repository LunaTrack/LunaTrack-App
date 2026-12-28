/** How long a button is held before its step repeats, in ms. Longer than a press takes. */
export const HOLD_DELAY_MS = 400

/** How often it then steps, in ms. */
export const HOLD_STEP_MS = 60

/**
 * Repeat a step for as long as a button is held.
 *
 * @param step Called after the first pause, and then over and over.
 * @returns Ends it; calling it again does nothing.
 */
export function repeatWhileHeld(step: () => void): () => void {
    let timer = setTimeout(function again() {
        timer = setTimeout(again, HOLD_STEP_MS)
        step()
    }, HOLD_DELAY_MS)

    return () => clearTimeout(timer)
}
