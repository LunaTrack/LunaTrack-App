import { app } from './app.svelte'
import { fetchLatestVersion, isNewer } from './appUpdate'
import { settings } from './settings.svelte'

/** Time from one check to the next. */
const NEXT_CHECK_MS = 24 * 60 * 60 * 1000

/** Time to the next check after one that failed, such as on the tracker's own Wi-Fi, which has no internet. */
const RETRY_MS = 60 * 60 * 1000

/**
 * Whether GitHub has a newer version of this app; the firmware of the device has its own store (`update.svelte.ts`). It
 * only tells the user, who then installs the new version themselves.
 */
export class AppUpdateStore {
    /** The version of the newest release if it is newer than this app. */
    newer = $state<string | null>(null)

    /** GitHub has not answered yet. */
    checking = $state(false)

    /** How the last check ended when it found nothing newer. An automatic check that failed leaves no trace here. */
    outcome = $state<'latest' | 'failed' | null>(null)

    /** The popup about the newer version waits to be closed. */
    popup = $state(false)

    // Plain fields: nothing renders from these.

    // Checks happen by themselves
    #automatic = false

    #timer: ReturnType<typeof setTimeout> | undefined

    // The check under way, which a second one joins
    #running: Promise<boolean> | null = null

    /** Check at the start of the app and then once a day, unless the user turned that off. Only this first check opens the popup. */
    async start(): Promise<void> {
        if (!settings.value.checkUpdates) return

        this.#automatic = true
        await this.#checkAndRepeat()

        if (this.#automatic && this.newer !== null && settings.value.updatePopup) this.popup = true
    }

    /** End the automatic checks. */
    stop(): void {
        this.#automatic = false
        clearTimeout(this.#timer)
    }

    /** Turn the automatic checks on, which checks at once, or off. */
    setAutomatic(checkUpdates: boolean): void {
        void settings.update({ checkUpdates })

        if (checkUpdates) {
            this.#automatic = true
            void this.#checkAndRepeat()
        } else this.stop()
    }

    /** The user asks for a check, so they also learn that it failed. */
    async checkNow(): Promise<void> {
        const answered = await this.#check()

        if (!answered) this.outcome = 'failed'
    }

    /** Close the popup; the version capsule goes on showing that there is a newer version. */
    dismiss(): void {
        this.popup = false
    }

    async #checkAndRepeat(): Promise<void> {
        const answered = await this.#check()

        // Turned off meanwhile
        if (!this.#automatic) return

        // Turning the checks off and on during one check leads here twice, and only one timer may stay
        clearTimeout(this.#timer)
        this.#timer = setTimeout(() => void this.#checkAndRepeat(), answered ? NEXT_CHECK_MS : RETRY_MS)
    }

    /** Ask GitHub, or wait for the answer to a question already asked. It never throws; false means no answer. */
    #check(): Promise<boolean> {
        this.#running ??= this.#ask().finally(() => (this.#running = null))

        return this.#running
    }

    async #ask(): Promise<boolean> {
        this.checking = true

        try {
            const version = await fetchLatestVersion()

            this.newer = isNewer(version, app.buildInfo?.version ?? '') ? version : null
            this.outcome = this.newer === null ? 'latest' : null

            return true
        } catch (error) {
            console.warn('could not check for a new version', error)

            return false
        } finally {
            this.checking = false
        }
    }
}

export const appUpdate = new AppUpdateStore()
