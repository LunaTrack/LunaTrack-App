import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { HOLD_DELAY_MS, HOLD_STEP_MS, repeatWhileHeld } from './hold'

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

// Property: a press that ends before the pause steps nothing itself, so the click is its only step.
test('a short press does not repeat', () => {
    const step = vi.fn()
    const stop = repeatWhileHeld(step)

    vi.advanceTimersByTime(HOLD_DELAY_MS - 1)
    stop()
    vi.advanceTimersByTime(1000)

    expect(step).not.toHaveBeenCalled()
})

// Property: a held button goes on stepping until it is let go, and not once more after that.
test('a held button repeats until it is let go', () => {
    const step = vi.fn()
    const stop = repeatWhileHeld(step)

    vi.advanceTimersByTime(HOLD_DELAY_MS + 3 * HOLD_STEP_MS)
    expect(step).toHaveBeenCalledTimes(4)

    stop()
    vi.advanceTimersByTime(1000)
    expect(step).toHaveBeenCalledTimes(4)
})

// Property: a step can end the repeat itself, as when the value reaches its limit.
test('a step can stop the repeat', () => {
    const stop = repeatWhileHeld(() => {
        count += 1
        stop()
    })
    let count = 0

    vi.advanceTimersByTime(HOLD_DELAY_MS + 10 * HOLD_STEP_MS)

    expect(count).toBe(1)
})
