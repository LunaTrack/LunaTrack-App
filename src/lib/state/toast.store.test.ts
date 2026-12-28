import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { INFO_TOAST_MS } from './toast'
import { toasts } from './toast.svelte'

beforeEach(() => vi.useFakeTimers())

afterEach(() => {
    for (const toast of toasts.items) toasts.dismiss(toast.id)

    vi.useRealTimers()
})

// Property: an info toast leaves by itself, and an error only when the user closes it.
test('an info toast leaves and an error stays', () => {
    toasts.info('saved')
    toasts.error('failed')

    vi.advanceTimersByTime(INFO_TOAST_MS)

    expect(toasts.items.map(toast => toast.message)).toEqual(['failed'])
})

// Property: a toast under the pointer stays for as long as that takes, and then has its full time again.
test('a held toast stays until it is let go', () => {
    toasts.info('saved')
    const { id } = toasts.items[0]

    toasts.hold(id)
    vi.advanceTimersByTime(10 * INFO_TOAST_MS)
    expect(toasts.items).toHaveLength(1)

    toasts.release(id)
    vi.advanceTimersByTime(INFO_TOAST_MS - 1)
    expect(toasts.items).toHaveLength(1)

    vi.advanceTimersByTime(1)
    expect(toasts.items).toHaveLength(0)
})

// Property: the pointer leaving an error does not make it leave.
test('letting an error go does not close it', () => {
    toasts.error('failed')
    const { id } = toasts.items[0]

    toasts.hold(id)
    toasts.release(id)
    vi.advanceTimersByTime(10 * INFO_TOAST_MS)

    expect(toasts.items).toHaveLength(1)
})
