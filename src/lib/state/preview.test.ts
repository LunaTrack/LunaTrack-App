import { describe, expect, it } from 'vitest'
import { PreviewQueue, targetKey } from './preview'

describe('targetKey', () => {
    it('is equal for edits of the same axis and different otherwise', () => {
        // Two frames of one drag must collapse, while two different axes must both be sent.
        const params = {} as never
        const a = targetKey({ kind: 'axis', item: 'gaze', side: 'left', axis: 'x', params })

        expect(targetKey({ kind: 'axis', item: 'gaze', side: 'left', axis: 'x', params })).toBe(a)
        expect(targetKey({ kind: 'resetAxis', item: 'gaze', side: 'left', axis: 'x' })).toBe(a)
        expect(targetKey({ kind: 'axis', item: 'gaze', side: 'left', axis: 'y', params })).not.toBe(a)
        expect(targetKey({ kind: 'lrSync', item: 'gaze', value: 0.1 })).toBe(
            targetKey({ kind: 'lrSync', item: 'gaze', value: 0.9 })
        )
    })
})

describe('PreviewQueue', () => {
    it('keeps only the newest value per target', () => {
        // A fast drag pushes many frames of a value, but one frame sends only the latest.
        const queue = new PreviewQueue<number>()

        queue.push('a', 1)
        queue.push('a', 2)
        queue.push('b', 10)
        queue.push('a', 3)

        expect(queue.size).toBe(2)
        expect(queue.drain()).toEqual([10, 3])
        expect(queue.size).toBe(0)
    })

    it('forgets a cancelled target', () => {
        // The final edit of a drag supersedes a preview that was not sent yet.
        const queue = new PreviewQueue<string>()

        queue.push('a', 'x')
        queue.push('b', 'y')
        queue.cancel('a')

        expect(queue.drain()).toEqual(['y'])
    })
})
