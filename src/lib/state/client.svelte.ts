import { getSession, getStats, listDevices, toError } from '../api/commands'
import type { ClientEvent, DeviceView, LogLine, SessionView, StatsView } from '../api/types'
import { reduceClientEvent, type ClientSnapshot } from './reducer'

/** Devices, session, stats and log, kept current by `client-event`. */
class ClientStore {
    devices = $state.raw<DeviceView[]>([])
    session = $state.raw<SessionView | null>(null)
    stats = $state.raw<StatsView | null>(null)
    log = $state.raw<LogLine[]>([])

    /** Fold one backend event into the state. */
    handle(event: ClientEvent): void {
        const snapshot: ClientSnapshot = { devices: this.devices, session: this.session, stats: this.stats, log: this.log }
        const next = reduceClientEvent(snapshot, event)

        // Unchanged parts keep their identity, so assigning all of them is cheap.
        this.devices = next.devices
        this.session = next.session
        this.stats = next.stats
        this.log = next.log
    }

    /** Drop all log lines. */
    clearLog(): void {
        this.log = []
    }

    /**
     * Fetch devices, session and stats once. Events are not replayed, so this runs at load and on demand.
     *
     * @returns The first error message, or null if all three succeeded.
     */
    async refresh(): Promise<string | null> {
        const results = await Promise.allSettled([listDevices(), getSession(), getStats()])
        const [devices, session, stats] = results

        if (devices.status === 'fulfilled') this.devices = devices.value
        if (session.status === 'fulfilled') this.session = session.value
        if (stats.status === 'fulfilled') this.stats = stats.value

        const failed = results.find(r => r.status === 'rejected')

        return failed ? toError(failed.reason).message : null
    }
}

/** The shared client state. */
export const client = new ClientStore()
