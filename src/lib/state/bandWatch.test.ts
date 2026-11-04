import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { readConfig } from '../api/commands'
import { DP } from '../components/settings/params'
import { bandPhase, bandWatch } from './bandWatch.svelte'
import { client } from './client.svelte'
import { TARGET_GLOBAL } from './config'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    readConfig: vi.fn()
}))

const answer = (value: number) => [{ param: DP.WIFI_BAND, target: TARGET_GLOBAL, value }]

describe('bandPhase', () => {
    const change = { from: 0, to: 1 }

    it('reads the new band as a success and the old one as the device going back', () => {
        expect(bandPhase(1, change)).toBe('switched')
        expect(bandPhase(0, change)).toBe('reverted')
    })

    it('admits it does not know for a third value, which another PC may have set', () => {
        expect(bandPhase(2, change)).toBe('unknown')
    })
})

describe('bandWatch', () => {
    beforeEach(() => {
        vi.useFakeTimers()
        vi.mocked(readConfig).mockReset()
        bandWatch.clear()
    })

    afterEach(() => vi.useRealTimers())

    it('does not ask before the device has acted, when it would report the new band anyway', async () => {
        vi.mocked(readConfig).mockResolvedValue(answer(1))

        void bandWatch.begin(0, 1)
        await vi.advanceTimersByTimeAsync(2000)

        expect(readConfig).not.toHaveBeenCalled()
        expect(bandWatch.change?.phase).toBe('waiting')
    })

    it('keeps asking through a lost connection and reports the device going back', async () => {
        vi.mocked(readConfig).mockRejectedValueOnce({ reason: 'TIMEOUT', detail: null, text: '' })
        vi.mocked(readConfig).mockRejectedValueOnce({ reason: 'LOCAL', detail: null, text: '' })
        vi.mocked(readConfig).mockResolvedValueOnce(answer(0))

        const watching = bandWatch.begin(0, 1)
        await vi.advanceTimersByTimeAsync(20_000)
        await watching

        expect(bandWatch.change?.phase).toBe('reverted')
    })

    it('gives up on a device that never answers', async () => {
        vi.mocked(readConfig).mockRejectedValue({ reason: 'LOCAL', detail: null, text: '' })

        const watching = bandWatch.begin(0, 1)
        await vi.advanceTimersByTimeAsync(100_000)
        await watching

        expect(bandWatch.change?.phase).toBe('unknown')
    })

    it('drops the change when the session has moved on to another device', async () => {
        const session = { state: { kind: 'idle' } as const, deviceName: null, encrypted: false }

        client.session = { ...session, deviceId: 'a' }
        vi.mocked(readConfig).mockResolvedValue(answer(0))

        const watching = bandWatch.begin(0, 1)
        client.session = { ...session, deviceId: 'b' }
        await vi.advanceTimersByTimeAsync(4000)
        await watching

        expect(bandWatch.change).toBeNull()
        expect(readConfig).not.toHaveBeenCalled()

        client.session = null
    })

    it('lets a newer change take over from an older one', async () => {
        vi.mocked(readConfig).mockResolvedValue(answer(2))

        const older = bandWatch.begin(0, 1)
        const newer = bandWatch.begin(1, 2)
        await vi.advanceTimersByTimeAsync(4000)
        await Promise.all([older, newer])

        expect(bandWatch.change).toEqual({ phase: 'switched', from: 1, to: 2, device: null })
    })

    it('stays with the device it began on after the session has lost it', async () => {
        vi.mocked(readConfig).mockResolvedValue(answer(0))
        client.session = { deviceId: 'a', deviceName: null, state: { kind: 'idle' } } as unknown as typeof client.session

        const watching = bandWatch.begin(0, 1)
        client.session = null
        await vi.advanceTimersByTimeAsync(4000)
        await watching

        expect(bandWatch.change).toMatchObject({ phase: 'reverted', device: 'a' })
    })
})
