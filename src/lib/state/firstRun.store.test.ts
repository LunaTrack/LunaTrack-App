import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { DeviceView, UiSettings } from '../api/types'
import { SAFETY_NOTICE_VERSION } from '../guides'
import { client } from './client.svelte'
import { FirstRunStore } from './firstRun.svelte'
import { DEFAULT_SETTINGS } from './settings'
import { settings } from './settings.svelte'

vi.mock('$app/navigation', () => ({ goto: vi.fn().mockResolvedValue(undefined) }))
vi.mock('$app/state', () => ({ page: { url: new URL('http://localhost/devices') } }))

beforeEach(() => {
    settings.value = DEFAULT_SETTINGS
    client.devices = []

    // The settings without the backend and the document
    vi.spyOn(settings, 'update').mockImplementation(async (patch: Partial<UiSettings>) => {
        settings.value = { ...settings.value, ...patch }

        return null
    })
})

describe('FirstRunStore', () => {
    it('welcomes a new user, shows the notice and goes on to the setup guide', () => {
        const store = new FirstRunStore()

        expect(store.open).toBe(true)
        expect(store.screen).toBe('welcome')

        store.next()
        expect(store.screen).toBe('safety')

        store.back()
        expect(store.screen).toBe('welcome')

        store.next()
        store.confirm()

        expect(store.open).toBe(false)
        expect(settings.value.safetyNotice).toBe(SAFETY_NOTICE_VERSION)
        expect(settings.value.tutorial).toBe('running')
    })

    it('shows only the notice on a PC with a paired tracker, and starts no tutorial', () => {
        // Someone who has used the app for long does not need the welcome, nor the tutorial by itself
        client.devices = [{ paired: true } as DeviceView]
        const store = new FirstRunStore()

        expect(store.screen).toBe('safety')

        store.confirm()

        expect(store.open).toBe(false)
        expect(settings.value.tutorial).toBe('new')
    })

    it('leaves a tutorial that was started, stopped or finished as it is', () => {
        // A new version of the notice must not throw the user back to the beginning
        for (const state of ['running', 'skipped', 'done'] as const) {
            settings.value = { ...DEFAULT_SETTINGS, tutorial: state, tutorialStep: 'models' }
            const store = new FirstRunStore()

            expect(store.screen, state).toBe('safety')

            store.confirm()

            expect(settings.value.tutorial, state).toBe(state)
            expect(settings.value.tutorialStep, state).toBe('models')
        }
    })

    it('stays away once the current notice was confirmed, and comes back for a newer one', () => {
        settings.value = { ...DEFAULT_SETTINGS, safetyNotice: SAFETY_NOTICE_VERSION }
        expect(new FirstRunStore().open).toBe(false)

        settings.value = { ...DEFAULT_SETTINGS, safetyNotice: SAFETY_NOTICE_VERSION - 1 }
        expect(new FirstRunStore().open).toBe(true)
    })

    it('greets a new user in the language of the PC, and leaves a chosen one alone', () => {
        const store = new FirstRunStore()

        store.greetIn('ko-KR')
        expect(settings.value.locale).toBe('ko')

        // A language without messages falls back to English
        store.greetIn('fr-FR')
        expect(settings.value.locale).toBe('en')

        // Someone who has used the app chose the language themselves
        settings.value = { ...DEFAULT_SETTINGS, tutorial: 'done' }
        store.greetIn('ko-KR')
        expect(settings.value.locale).toBe('en')
    })
})
