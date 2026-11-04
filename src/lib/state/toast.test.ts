import { describe, expect, it } from 'vitest'
import { MAX_TOASTS, pushToast, type Toast } from './toast'

const toast = (id: number, message = `message ${id}`): Toast => ({ id, tone: 'error', message })

describe('pushToast', () => {
    it('adds new toasts at the end', () => {
        expect(pushToast([toast(1)], toast(2)).map(item => item.id)).toEqual([1, 2])
    })

    it('replaces a repeat of a showing message', () => {
        // A retried action must not stack the same failure.
        expect(pushToast([toast(1, 'same'), toast(2)], toast(3, 'same')).map(item => item.id)).toEqual([2, 3])
    })

    it('drops the oldest beyond the limit', () => {
        // A burst of failures must not cover the page.
        const full = Array.from({ length: MAX_TOASTS }, (_, index) => toast(index))

        expect(pushToast(full, toast(99)).map(item => item.id)).toEqual([1, 2, 3, 99])
    })
})
