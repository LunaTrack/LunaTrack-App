import { SAFETY_NOTICE_VERSION } from '../guides'
import { client } from './client.svelte'
import { normalizeLocale } from './settings'
import { settings } from './settings.svelte'
import { tutorial } from './tutorial.svelte'

/**
 * What covers the app until the user has confirmed the current safety notice. Someone new to the app is welcomed first and
 * goes on to the tutorial; everybody else sees the notice alone. It lives here and not in its component, so the layout
 * knows about it.
 */
export class FirstRunStore {
    // The user is past the welcome
    #welcomed = $state(false)

    open = $derived(settings.value.safetyNotice < SAFETY_NOTICE_VERSION)

    /** Nobody has set anything up on this PC yet: it knows no tracker, and the tutorial was never started. */
    fresh = $derived(settings.value.tutorial === 'new' && !client.devices.some(device => device.paired))

    screen = $derived<'welcome' | 'safety'>(this.fresh && !this.#welcomed ? 'welcome' : 'safety')

    /**
     * Welcome a new user in the language of the PC, as far as the app has it. They can change it on the same screen.
     *
     * @param language Language tag of the PC, such as `ko-KR`.
     */
    greetIn(language: string): void {
        if (!this.open || !this.fresh) return

        const locale = normalizeLocale(language.split('-')[0])

        if (locale !== settings.value.locale) void settings.update({ locale })
    }

    /** Go on from the welcome to the safety notice. */
    next(): void {
        this.#welcomed = true
    }

    /** Go back to the welcome. */
    back(): void {
        this.#welcomed = false
    }

    /** The user confirmed the notice, so the app opens. A new user goes on with setting up the tracker. */
    confirm(): void {
        const { fresh } = this

        void settings.update({ safetyNotice: SAFETY_NOTICE_VERSION })

        if (fresh) tutorial.start()
    }
}

export const firstRun = new FirstRunStore()
