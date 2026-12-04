import { connectVr, disconnectVr, getVrStatus, setVrPreview, toError } from '$lib/api/commands'
import type { VrStatus } from '$lib/api/types'

/** How often the status is read again while something shows it, so a SteamVR that closes shows. */
const REFRESH_MS = 1000

/** The SteamVR connection: read while a component shows it. The backend connects by itself while SteamVR runs. */
class VrStore {
    status = $state<VrStatus | null>(null)
    connecting = $state(false)

    #users = 0
    #timer: ReturnType<typeof setInterval> | null = null

    /** Whether calibrations can run in the headset now. */
    get connected(): boolean {
        return this.status?.connected === true
    }

    /**
     * Keep the status fresh while the caller is mounted.
     *
     * @returns The function that ends this use.
     */
    use(): () => void {
        if (this.#users++ === 0) {
            void this.refresh()
            this.#timer = setInterval(() => void this.refresh(), REFRESH_MS)
        }

        return () => {
            if (--this.#users === 0 && this.#timer) {
                clearInterval(this.#timer)
                this.#timer = null
            }
        }
    }

    async refresh(): Promise<void> {
        try {
            this.status = await getVrStatus()
        } catch {
            // The next refresh tries again.
        }
    }

    /**
     * Connect to SteamVR, starting it if needed.
     *
     * @returns Why it failed, or null.
     */
    async connect(): Promise<string | null> {
        return this.#change(connectVr)
    }

    /**
     * Let go of SteamVR. It stays disconnected, without connecting by itself, until the next connect.
     *
     * @returns Why it failed, or null.
     */
    async disconnect(): Promise<string | null> {
        return this.#change(disconnectVr)
    }

    /**
     * Turn the preview on or off.
     *
     * @returns Why it failed, or null.
     */
    async setPreview(on: boolean): Promise<string | null> {
        return this.#change(() => setVrPreview(on))
    }

    async #change(call: () => Promise<VrStatus>): Promise<string | null> {
        this.connecting = true

        try {
            this.status = await call()

            return this.status.error
        } catch (error) {
            return toError(error).message
        } finally {
            this.connecting = false
        }
    }
}

export const vr = new VrStore()
