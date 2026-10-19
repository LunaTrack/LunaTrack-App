import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { debounce } from './debounce'

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

describe('debounce', () => {
    // Property: a burst of calls runs once, with the arguments of the last call, after the quiet time.
    it('runs once with the latest arguments after the quiet time', () => {
        const fn = vi.fn()
        const debounced = debounce(fn, 200)

        debounced(1)
        vi.advanceTimersByTime(150)
        debounced(2)
        vi.advanceTimersByTime(150)
        expect(fn).not.toHaveBeenCalled()

        vi.advanceTimersByTime(50)
        expect(fn).toHaveBeenCalledExactlyOnceWith(2)
    })

    // Property: flush runs the pending call at once and the timer does not run it a second time.
    it('flushes the pending call immediately and only once', () => {
        const fn = vi.fn()
        const debounced = debounce(fn, 200)

        debounced('a')
        debounced.flush()
        vi.advanceTimersByTime(500)

        expect(fn).toHaveBeenCalledExactlyOnceWith('a')
    })

    // Property: flush without a pending call does nothing, so cleanup code may call it unconditionally.
    it('ignores a flush with nothing pending', () => {
        const fn = vi.fn()

        debounce(fn, 200).flush()

        expect(fn).not.toHaveBeenCalled()
    })

    // Property: a cancelled call never runs.
    it('drops the pending call on cancel', () => {
        const fn = vi.fn()
        const debounced = debounce(fn, 200)

        debounced(1)
        debounced.cancel()
        vi.advanceTimersByTime(500)

        expect(fn).not.toHaveBeenCalled()
    })
})
