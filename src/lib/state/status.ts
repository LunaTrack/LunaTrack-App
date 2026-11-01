import { m } from '$lib/paraglide/messages'
import type { DeviceView, SessionView } from '../api/types'
import type { Tone } from '../ui/tone'

/** What a device list row says about a device. */
export type DeviceStatusKind =
    'running' | 'reconnecting' | 'connected' | 'needsPairing' | 'inUseElsewhere' | 'notPaired' | 'available' | 'offline'

/** What the header pill says about the session: the device kinds plus the states only a session has. */
export type SessionStatusKind = DeviceStatusKind | 'connecting' | 'pairing' | 'idle'

/** Status of one device with the colour to show it in. */
export interface DeviceStatus {
    tone: Tone
    kind: DeviceStatusKind
}

/** Content of the header status pill. */
export interface SessionSummary {
    tone: Tone
    /** The session's device, or null when there is none. */
    name: string | null
    stateKind: SessionStatusKind
    /** Mean UI frame rate of the cameras in capture while it runs; null when none is. */
    fps: number | null
}

const TONES: Record<SessionStatusKind, Tone> = {
    running: 'ok',
    connected: 'ok',
    reconnecting: 'warn',
    connecting: 'warn',
    pairing: 'warn',
    needsPairing: 'warn',
    inUseElsewhere: 'warn',
    notPaired: 'info',
    available: 'info',
    idle: 'neutral',
    offline: 'bad'
}

/**
 * Describe a device. The checks run from the most specific state to the least.
 *
 * @param device The device row.
 * @param session The session snapshot, if any.
 */
export function deviceStatus(device: DeviceView, session: SessionView | null): DeviceStatus {
    const state = session !== null && session.deviceId === device.deviceId ? session.state : null

    const kind = ((): DeviceStatusKind => {
        if (device.connected && state?.kind === 'connected' && state.capture === 'running') return 'running'

        // A recovering session still counts as connected, so this must be checked before plain "connected".
        if (device.connected && state?.kind === 'recovering') return 'reconnecting'
        if (device.connected) return 'connected'
        if (device.needsPairing) return 'needsPairing'
        if (device.active) return 'inUseElsewhere'

        // Never paired, or forgotten: it is there, but only the key can connect it.
        if (!device.paired && device.discovered) return 'notPaired'
        if (device.discovered) return 'available'

        return 'offline'
    })()

    return { tone: TONES[kind], kind }
}

/**
 * Summarize the session for the header pill.
 *
 * @param session The session snapshot, if any.
 * @param devices All devices; used to notice that another PC took the device over.
 * @param fps UI frame rate per camera.
 * @param excluded Per camera, whether the device left it out of capture; missing entries count as in capture.
 */
export function sessionSummary(
    session: SessionView | null,
    devices: readonly DeviceView[],
    fps: readonly number[],
    excluded: readonly boolean[] = []
): SessionSummary {
    if (session === null) return { tone: TONES.idle, name: null, stateKind: 'idle', fps: null }

    const device = devices.find(d => d.deviceId === session.deviceId)
    const name = session.deviceName ?? device?.name ?? null
    const state = session.state

    const stateKind = ((): SessionStatusKind => {
        switch (state.kind) {
            case 'connected':
                return state.capture === 'running' ? 'running' : 'connected'
            case 'recovering':
                return 'reconnecting'
            case 'connecting':
                return 'connecting'
            case 'pairing':
                return 'pairing'
            // The backend reports `discovered` whenever it sees any device but has no session, so the session itself is not connected.
            case 'discovered':
                return 'idle'
            // Another PC took the device over, or this device's session was connected elsewhere: the device is in use by someone else.
            case 'takenOver':
                return 'inUseElsewhere'
            case 'idle':
            case 'offline':
                // The session lost the device because another PC took it over.
                if (device?.active && !device.connected) return 'inUseElsewhere'

                return state.kind
        }
    })()

    // A camera left out of capture sends nothing by design, so averaging its 0 would hide how the others are doing.
    const inCapture = fps.filter((_, camera) => !excluded[camera])
    const mean =
        stateKind === 'running' && inCapture.length > 0
            ? inCapture.reduce((sum, value) => sum + value, 0) / inCapture.length
            : null

    // On the capture side, connected-but-idle is "ready" (blue); only a running capture is the green state.
    const tone: Tone = stateKind === 'connected' ? 'info' : TONES[stateKind]

    return { tone, name, stateKind, fps: mean === null ? null : Math.round(mean) }
}

/** Localized text of a status kind. Messages are not reactive, so call this while rendering. */
export function statusLabel(kind: SessionStatusKind): string {
    switch (kind) {
        case 'running':
            return m.status_running()
        case 'connected':
            return m.status_connected()
        case 'reconnecting':
            return m.status_reconnecting()
        case 'connecting':
            return m.status_connecting()
        case 'pairing':
            return m.status_pairing()
        case 'needsPairing':
            return m.status_needs_pairing()
        case 'inUseElsewhere':
            return m.status_in_use_elsewhere()
        case 'notPaired':
            return m.status_not_paired()
        case 'available':
            return m.status_available()
        case 'idle':
            return m.status_idle()
        case 'offline':
            return m.status_offline()
    }
}
