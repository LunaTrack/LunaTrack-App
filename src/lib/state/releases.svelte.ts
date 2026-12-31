import { getDeviceInfo } from '../api/commands'
import { app } from './app.svelte'
import { client } from './client.svelte'
import { fetchLatestVersion, newerThan, NO_VERSIONS, PRODUCTS, type Product, type Versions } from './releases'
import { settings } from './settings.svelte'
import { tracking } from './tracking.svelte'
import { releaseOf } from './update'

/** Time from one check to the next. */
const NEXT_CHECK_MS = 24 * 60 * 60 * 1000

/** Time to the next check after one that failed, such as on the tracker's own Wi-Fi, which has no internet. */
const RETRY_MS = 60 * 60 * 1000

/**
 * Whether GitHub has newer versions of this app, of the connected tracker's firmware and of the LunaTrack-LEAP model in
 * use. It only tells the user, who then installs them themselves; `update.svelte.ts` installs a firmware file.
 */
export class ReleaseStore {
    /** GitHub has not answered yet. */
    checking = $state(false)

    /**
     * How the last check ended when it found no newer app. An automatic check that failed leaves no trace here.
     */
    outcome = $state<'latest' | 'failed' | null>(null)

    #latest = $state.raw(NO_VERSIONS)

    // The firmware of the connected device, without its build; null also when it can't be compared
    #firmware = $state<string | null>(null)

    // What the check at the start found, which is all that popups tell about
    #announced = $state.raw(NO_VERSIONS)

    // The products whose popup the user closed
    #dismissed = $state.raw<Product[]>([])

    /** The versions in use. Only a LunaTrack-LEAP model has one, and only while it is the eye model. */
    readonly running = $derived.by<Versions>(() => {
        const state = tracking.state
        const eyeModel = state?.models.find(model => model.id === state.eye.modelId)

        return { app: app.buildInfo?.version ?? null, firmware: this.#firmware, leap: eyeModel?.version ?? null }
    })

    /** The newest releases, each only if it is newer than what is in use. */
    readonly newer = $derived(newerThan(this.#latest, this.running))

    /**
     * The product whose popup waits to be closed. The firmware's comes once the device is connected, which can be long
     * after the check.
     */
    readonly popup = $derived.by<Product | null>(() => {
        if (!settings.value.checkUpdates || !settings.value.updatePopup) return null

        const newer = newerThan(this.#announced, this.running)

        return PRODUCTS.find(product => newer[product] !== null && !this.#dismissed.includes(product)) ?? null
    })

    // Plain fields: nothing renders from these.

    // Checks happen by themselves
    #automatic = false

    #timer: ReturnType<typeof setTimeout> | undefined

    // The check under way, which a second one joins
    #running: Promise<boolean> | null = null

    // Counts the connections, so an answer from one that ended is ignored
    #connection = 0

    /**
     * Find out what is in use, then check at the start of the app and once a day, unless the user turned that off. Only
     * this first check leads to popups, so none covers a running session.
     */
    async start(): Promise<void> {
        // From here on, `deviceConnected` and the tracking store keep these current
        if (client.session?.state.kind === 'connected') void this.deviceConnected()
        if (tracking.state === null) await tracking.refresh()

        if (!settings.value.checkUpdates) return

        this.#automatic = true
        await this.#checkAndRepeat()

        // A model chosen later gets no popup: whoever chooses an old one sees the note beside it. The firmware is
        // compared once a device is connected.
        if (this.#automatic && settings.value.updatePopup) this.#announced = { ...this.newer, firmware: this.#latest.firmware }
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

    /** Close the popup; the pages where the user updates go on showing that there is a newer version. */
    dismiss(): void {
        if (this.popup !== null) this.#dismissed = [...this.#dismissed, this.popup]
    }

    /** Read which firmware a device runs that has just connected. A failure leaves it unknown until the next connection. */
    async deviceConnected(): Promise<void> {
        const connection = ++this.#connection
        this.#firmware = null

        try {
            const { c5Identity } = await getDeviceInfo()

            if (connection === this.#connection) this.#firmware = releaseOf(c5Identity)?.join('.') ?? null
        } catch (error) {
            console.warn('could not read the firmware version', error)
        }
    }

    /** Forget the firmware: the next connection may be to another device, or to other firmware after an update. */
    deviceLost(): void {
        this.#connection++
        this.#firmware = null
    }

    async #checkAndRepeat(): Promise<void> {
        const answered = await this.#check()

        // Turned off meanwhile
        if (!this.#automatic) return

        // Turning the checks off and on during one check leads here twice, and only one timer may stay
        clearTimeout(this.#timer)
        this.#timer = setTimeout(() => void this.#checkAndRepeat(), answered ? NEXT_CHECK_MS : RETRY_MS)
    }

    /** Ask GitHub, or wait for the answer to a question already asked. It never throws; false means an answer is missing. */
    #check(): Promise<boolean> {
        this.#running ??= this.#ask().finally(() => (this.#running = null))

        return this.#running
    }

    /** Ask about every product, also those not in use, since a device or a model may come later. */
    async #ask(): Promise<boolean> {
        this.checking = true

        const latest = { ...this.#latest }
        let answered = true

        await Promise.all(
            PRODUCTS.map(async product => {
                try {
                    latest[product] = await fetchLatestVersion(product)
                } catch (error) {
                    console.warn(`could not check for a new version (${product})`, error)
                    answered = false
                }
            })
        )

        this.#latest = latest
        if (answered) this.outcome = this.newer.app === null ? 'latest' : null
        this.checking = false

        return answered
    }
}

export const releases = new ReleaseStore()
