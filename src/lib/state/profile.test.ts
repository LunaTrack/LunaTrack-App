import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getUiSettings, saveCaptureProfile, setCaptureAutoSave } from '../api/commands'
import type { ProfileView } from '../api/types'
import { profile } from './profile.svelte'
import { toasts } from './toast.svelte'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    getUiSettings: vi.fn(),
    saveCaptureProfile: vi.fn(),
    setCaptureAutoSave: vi.fn()
}))

const view = (change: Partial<ProfileView>): ProfileView => ({
    deviceId: 'a',
    sync: 'synced',
    error: null,
    deviceCopy: 'unknown',
    autoSave: false,
    saving: false,
    ...change
})

/** Let a load get past the save it waits for. */
async function settle(): Promise<void> {
    for (let i = 0; i < 5; i++) await Promise.resolve()
}

beforeEach(() => {
    vi.mocked(getUiSettings).mockReset().mockRejectedValue('not in this test')
    vi.mocked(saveCaptureProfile).mockReset()
    vi.mocked(setCaptureAutoSave).mockReset()
    profile.value = null
    profile.error = null
    toasts.items = []
})

describe('Save to device', () => {
    it('is possible whenever the device runs the profile, also when its copy counts as the same', () => {
        profile.adopt(view({ deviceCopy: 'same' }))
        expect(profile.canSave).toBe(true)

        profile.adopt(view({ saving: true }))
        expect(profile.canSave).toBe(false)

        profile.adopt(view({ sync: 'failed' }))
        expect(profile.canSave).toBe(false)
    })

    it('says that it worked, and keeps a failure on the panel', async () => {
        vi.mocked(saveCaptureProfile).mockResolvedValueOnce(view({ deviceCopy: 'same' }))
        await profile.save()

        expect(toasts.items.map(toast => toast.tone)).toEqual(['info'])
        expect(profile.error).toBeNull()

        vi.mocked(saveCaptureProfile).mockRejectedValueOnce('no answer')
        await profile.save()

        expect(toasts.items).toHaveLength(1)
        expect(profile.error).toBe('no answer')
    })
})

describe('Save to the device automatically', () => {
    it('reports a failure where the switch is, not on the Tracking panel', async () => {
        vi.mocked(setCaptureAutoSave).mockRejectedValueOnce('no answer')
        await profile.setAutoSave(true)

        expect(toasts.items.map(toast => toast.tone)).toEqual(['error'])
        expect(profile.error).toBeNull()
    })
})

describe('the end of a push', () => {
    it('brings the crops of the device, once per outcome', async () => {
        profile.adopt(view({ sync: 'syncing' }))
        profile.adopt(view({ sync: 'failed', error: 'no answer' }))
        profile.adopt(view({ sync: 'failed', error: 'no answer' }))
        await settle()
        expect(getUiSettings).toHaveBeenCalledTimes(1)

        profile.adopt(view({ sync: 'synced' }))
        await settle()
        expect(getUiSettings).toHaveBeenCalledTimes(2)
    })
})
