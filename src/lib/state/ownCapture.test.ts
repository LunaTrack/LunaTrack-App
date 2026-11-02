import { beforeEach, describe, expect, it, vi } from 'vitest'
import { startCapture, stopCapture } from '../api/commands'
import { OwnCapture } from './ownCapture.svelte'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    startCapture: vi.fn(),
    stopCapture: vi.fn()
}))

beforeEach(() => {
    vi.mocked(startCapture).mockReset()
    vi.mocked(stopCapture).mockReset()
})

describe('OwnCapture', () => {
    it('leaves capture alone that it did not start', async () => {
        await new OwnCapture().stop()

        expect(stopCapture).not.toHaveBeenCalled()
    })

    it('stops what it started, once', async () => {
        const own = new OwnCapture()
        vi.mocked(startCapture).mockResolvedValue(1)
        vi.mocked(stopCapture).mockResolvedValue(undefined)

        await own.start()
        await own.stop()
        await own.stop()

        expect(stopCapture).toHaveBeenCalledOnce()
    })

    it('waits for a start on its way, so closing during it cannot leave capture running', async () => {
        const own = new OwnCapture()
        let started = (_epoch: number) => {}
        vi.mocked(startCapture).mockImplementation(() => new Promise(resolve => (started = resolve)))
        vi.mocked(stopCapture).mockResolvedValue(undefined)

        void own.start()
        const stopping = own.stop()
        expect(stopCapture).not.toHaveBeenCalled()

        started(1)
        await stopping

        expect(stopCapture).toHaveBeenCalledOnce()
    })

    it('reports a failed stop and still owns the capture, so a second try can stop it', async () => {
        const own = new OwnCapture()
        vi.mocked(startCapture).mockResolvedValue(1)
        vi.mocked(stopCapture).mockRejectedValueOnce('no response from the device')
        vi.mocked(stopCapture).mockResolvedValueOnce(undefined)

        await own.start()

        expect(await own.stop()).toBe('no response from the device')
        expect(own.started).toBe(true)
        expect(await own.stop()).toBeNull()
    })
})
