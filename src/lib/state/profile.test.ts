import { beforeEach, describe, expect, it, vi } from 'vitest'
import { getUiSettings, saveCaptureProfile } from '../api/commands'
import type { ProfileView } from '../api/types'
import { profile } from './profile.svelte'
import { toasts } from './toast.svelte'

vi.mock('../api/commands', async importActual => ({
    ...(await importActual<typeof import('../api/commands')>()),
    getUiSettings: vi.fn(),
    saveCaptureProfile: vi.fn()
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

beforeEach(() => {
    vi.mocked(getUiSettings).mockReset().mockRejectedValue('not in this test')
    vi.mocked(saveCaptureProfile).mockReset()
    profile.value = null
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

describe('the end of a push', () => {
    it('brings the crops of the device, once per outcome', () => {
        profile.adopt(view({ sync: 'syncing' }))
        profile.adopt(view({ sync: 'failed', error: 'no answer' }))
        profile.adopt(view({ sync: 'failed', error: 'no answer' }))
        expect(getUiSettings).toHaveBeenCalledTimes(1)

        profile.adopt(view({ sync: 'synced' }))
        expect(getUiSettings).toHaveBeenCalledTimes(2)
    })
})
