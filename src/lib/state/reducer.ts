import type { CaptureView, ClientEvent, DeviceView, LogLine, SessionState, SessionView, StatsView } from '../api/types'
import { appendLog } from './log'

/** Everything the `client-event` stream feeds. */
export interface ClientSnapshot {
    devices: DeviceView[]
    session: SessionView | null
    stats: StatsView | null
    log: LogLine[]
}

/** The snapshot before any data has arrived. */
export const EMPTY_SNAPSHOT: ClientSnapshot = { devices: [], session: null, stats: null, log: [] }

/**
 * Apply one client event to a snapshot. Pure: unchanged parts keep their identity.
 *
 * @param snapshot The current state.
 * @param event The event received from the backend.
 */
export function reduceClientEvent(snapshot: ClientSnapshot, event: ClientEvent): ClientSnapshot {
    switch (event.type) {
        case 'devices':
            return { ...snapshot, devices: event.data }
        case 'session':
            return { ...snapshot, session: event.data }
        case 'stats':
            return { ...snapshot, stats: event.data }
        case 'log':
            return { ...snapshot, log: appendLog(snapshot.log, event.data) }
        case 'device':
            // A notice for the configuration forms; nothing here depends on it.
            return snapshot
    }
}

/** Which capture buttons make sense in a session state. */
export interface CaptureAvailability {
    start: boolean
    stop: boolean
    restart: boolean
    status: boolean
}

/**
 * Decide which capture controls to enable. Only a connected session accepts capture commands.
 *
 * @param state The session state, or null before the first snapshot.
 */
export function captureAvailability(state: SessionState | null): CaptureAvailability {
    const none: CaptureAvailability = { start: false, stop: false, restart: false, status: false }
    if (state === null || state.kind !== 'connected') return none

    const capture: CaptureView = state.capture

    return {
        start: capture === 'stopped' || capture === 'fault',
        stop: capture === 'running' || capture === 'starting',
        restart: capture === 'running',
        status: true
    }
}
