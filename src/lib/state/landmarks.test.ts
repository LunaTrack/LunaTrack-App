import { beforeEach, describe, expect, it, vi } from 'vitest'
import { subscribeLandmarks, unsubscribeLandmarks } from '../api/landmarks'
import { landmarks } from './landmarks'

vi.mock('../api/landmarks', () => ({
    subscribeLandmarks: vi.fn(async () => {}),
    unsubscribeLandmarks: vi.fn(async () => {})
}))

/** Let the store's queued subscribe and unsubscribe calls run. */
const settle = () => new Promise(resolve => setTimeout(resolve, 0))

describe('landmarks', () => {
    beforeEach(() => {
        vi.mocked(subscribeLandmarks).mockClear()
        vi.mocked(unsubscribeLandmarks).mockClear()
    })

    // Property: the backend is subscribed once while any view holds it, and released when the last one lets go.
    it('subscribes while held', async () => {
        const first = landmarks.hold()
        const second = landmarks.hold()
        await settle()

        expect(subscribeLandmarks).toHaveBeenCalledTimes(1)

        first()
        first()
        await settle()
        expect(unsubscribeLandmarks).not.toHaveBeenCalled()

        second()
        await settle()
        expect(unsubscribeLandmarks).toHaveBeenCalledTimes(1)
    })

    // Property: a change replaces a camera's points and counts up its version; null clears them.
    it('keeps the newest points per camera', () => {
        const release = landmarks.hold()
        const before = landmarks.version(1)

        landmarks.receive([{ camera: 1, points: [[0.5, 0.5]], refused: true }])
        expect(landmarks.points(1)).toEqual([[0.5, 0.5]])
        expect(landmarks.refused(1)).toBe(true)
        expect(landmarks.points(0)).toBeNull()
        expect(landmarks.version(1)).toBe(before + 1)

        landmarks.receive([{ camera: 1, points: null, refused: false }])
        expect(landmarks.points(1)).toBeNull()

        release()
    })

    // Property: once nobody holds the subscription, the last points are not kept as if current.
    it('forgets the points when released', () => {
        const release = landmarks.hold()
        landmarks.receive([{ camera: 0, points: [[0.1, 0.2]], refused: false }])

        release()

        expect(landmarks.points(0)).toBeNull()
    })
})
