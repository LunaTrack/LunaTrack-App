import { DP } from '../components/settings/params'
import { TARGET_GLOBAL } from './config'
import { client } from './client.svelte'
import { config } from './config.svelte'

/** Where a band change stands. */
export type BandPhase = 'waiting' | 'switched' | 'reverted' | 'unknown'

/** A band change and how it went. */
export interface BandChange {
    phase: BandPhase
    from: number
    to: number
    /** The device it began on: the session may lose it while it changes band. */
    device: string | null
}

/** First look: the device acts on the change 200 ms after its reply, and until then it reports the new band anyway. */
const FIRST_CHECK_MS = 3000

/** Between looks. The device goes back after 30 s, and the PC needs a moment to reconnect. */
const CHECK_MS = 3000

/** When to stop looking: a device still silent by then has a problem of another kind. */
const GIVE_UP_MS = 90_000

/**
 * What an answer says about a band change. The connection could only come back on a band that works, so the value the
 * device reports is the outcome.
 *
 * @param value The band the device reports.
 * @param change The change.
 */
export function bandPhase(value: number, change: { from: number; to: number }): BandPhase {
    if (value === change.to) return 'switched'
    if (value === change.from) return 'reverted'

    return 'unknown'
}

/** Follows a band change until the device has answered on one band or the other. */
class BandWatch {
    change = $state.raw<BandChange | null>(null)

    /** Forget the last outcome. */
    clear(): void {
        this.change = null
    }

    /**
     * Follow a change the device has accepted.
     *
     * @param from The band before.
     * @param to The band asked for.
     * @returns How it went, or null when another change or another device took its place.
     */
    async begin(from: number, to: number): Promise<BandPhase | null> {
        const device = client.session?.deviceId ?? null
        const change: BandChange = { phase: 'waiting', from, to, device }
        const started = performance.now()

        this.change = change

        await new Promise(resolve => setTimeout(resolve, FIRST_CHECK_MS))

        // A newer change takes over from this one.
        while (this.change === change) {
            const key = { param: DP.WIFI_BAND, target: TARGET_GLOBAL }

            // Another device's answer says nothing about this change.
            const current = client.session?.deviceId ?? null

            if (current !== null && current !== device) {
                this.change = null

                return null
            }

            if (await config.device.refresh([key])) {
                return this.finish(change, bandPhase(config.device.numeric(key.param, key.target), change))
            }

            if (performance.now() - started > GIVE_UP_MS) return this.finish(change, 'unknown')

            await new Promise(resolve => setTimeout(resolve, CHECK_MS))
        }

        return null
    }

    /** Record how a change went, unless a newer one took over meanwhile. */
    private finish(change: BandChange, phase: BandPhase): BandPhase | null {
        if (this.change !== change) return null

        this.change = { ...change, phase }

        return phase
    }
}

/** The band change being followed, or the outcome of the last one. */
export const bandWatch = new BandWatch()
