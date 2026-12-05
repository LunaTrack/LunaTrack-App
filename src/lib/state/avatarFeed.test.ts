import { beforeEach, describe, expect, it, vi } from 'vitest'
import { subscribePreview, unsubscribePreview } from '../api/commands'
import type { PreviewFrame } from '../api/types'
import { avatarFeed } from './avatarFeed'

vi.mock('../api/commands', () => ({
    subscribePreview: vi.fn(),
    unsubscribePreview: vi.fn(async () => {})
}))

/** Let the feed's queued subscribe and unsubscribe calls run. */
const settle = () => new Promise(resolve => setTimeout(resolve, 0))

describe('avatarFeed', () => {
    let send: (frame: PreviewFrame) => void

    beforeEach(() => {
        vi.mocked(unsubscribePreview).mockClear()
        vi.mocked(subscribePreview).mockReset()
        vi.mocked(subscribePreview).mockImplementation(async onFrame => {
            send = onFrame

            return ['jawOpen']
        })
    })

    // Property: the backend is subscribed once while any view holds it, and released when the last one lets go.
    it('subscribes while held', async () => {
        const first = avatarFeed.hold()
        const second = avatarFeed.hold()
        await settle()

        expect(subscribePreview).toHaveBeenCalledTimes(1)
        expect(avatarFeed.names).toEqual(['jawOpen'])

        first()
        first()
        await settle()
        expect(unsubscribePreview).not.toHaveBeenCalled()

        second()
        await settle()
        expect(unsubscribePreview).toHaveBeenCalledTimes(1)
    })

    // Property: what was shown does not outlive the last view, and a late frame does not bring it back.
    it('forgets the values on release', async () => {
        const release = avatarFeed.hold()
        await settle()

        send({ values: [0.5] })
        expect(avatarFeed.values).toEqual([0.5])

        release()
        send({ values: [0.7] })
        await settle()

        expect(avatarFeed.values).toEqual([])
    })
})
