import { describe, expect, it } from 'vitest'
import type { DeviceView, SessionState, SessionView, StreamStatsView } from '../api/types'
import { cameraWarning, deviceStatus, leftOutHint, leftOutLabel, sessionSummary } from './status'

const device = (patch: Partial<DeviceView> = {}): DeviceView => ({
    deviceId: 'a1',
    name: 'LunaTrack C5',
    addr: null,
    discovered: false,
    active: false,
    paired: true,
    connected: false,
    needsPairing: false,
    autoConnect: false,
    encryptData: true,
    encryptionRefused: false,
    lastSeenUnixMs: null,
    inUseBy: null,
    ...patch
})

const session = (state: SessionState, deviceId: string | null = 'a1'): SessionView => ({
    state,
    deviceId,
    deviceName: 'LunaTrack C5',
    encrypted: false
})

/** The statistics of one camera stream. */
const stats = (patch: Partial<StreamStatsView>): StreamStatsView => ({
    stream: 0,
    recordsPerS: 0,
    chunksLost: 0,
    duplicates: 0,
    stale: 0,
    framesDecoded: 0,
    framesDiscarded: 0,
    windowDecoded: 0,
    windowDiscarded: 0,
    decodeFps: 0,
    framesForwarded: 0,
    framesSuperseded: 0,
    excluded: false,
    excludedReason: null,
    ...patch
})

/** Statistics of cameras that decode at the given rates, with the given ones left out of capture. */
const streams = (rates: number[], excluded: number[] = []) =>
    rates.map((decodeFps, stream) => stats({ stream, decodeFps, excluded: excluded.includes(stream) }))

const running: SessionState = { kind: 'connected', capture: 'running', epoch: 7 }
const stopped: SessionState = { kind: 'connected', capture: 'stopped', epoch: null }

describe('cameraWarning', () => {
    const noFrames = stats({ excluded: true, excludedReason: 'noFrames' })

    it('says nothing about a camera in capture', () => {
        expect(cameraWarning(stats({}), session(running))).toBeNull()
        expect(cameraWarning(null, session(running))).toBeNull()
    })

    it('gives the reason of a camera left out', () => {
        expect(cameraWarning(noFrames, session(running))).toBe('noFrames')
        expect(cameraWarning(noFrames, session({ kind: 'recovering', reason: 'x' }))).toBe('noFrames')
    })

    it('tells a reconnection from a camera that could not be brought back', () => {
        const reconnecting = stats({ excluded: true, excludedReason: 'reconnecting' })

        expect(cameraWarning(reconnecting, session(running))).toBe('reconnecting')
        expect(leftOutLabel('reconnecting')).not.toBe(leftOutLabel('noFrames'))
    })

    it('suggests the cable only where a loose one can be the cause', () => {
        expect(leftOutHint('reconnecting')).toBeTruthy()
        expect(leftOutHint('noFrames')).toBe(leftOutHint('reconnecting'))
        expect(leftOutHint('verifyFailed')).toBeUndefined()
    })

    it('falls back to a fault when no reason is known', () => {
        expect(cameraWarning(stats({ excluded: true }), session(stopped))).toBe('faulted')
    })

    it('drops the warning once the session lost its device, though the statistics stay', () => {
        expect(cameraWarning(noFrames, session({ kind: 'offline' }))).toBeNull()
        expect(cameraWarning(noFrames, null)).toBeNull()
    })
})

describe('deviceStatus', () => {
    // Property: the most specific state wins, so a running capture is never shown as plain "connected".
    it('reports Running when this client is connected and capture runs', () => {
        expect(deviceStatus(device({ connected: true }), session(running))).toEqual({ tone: 'ok', kind: 'running' })
    })

    // Property: a connected device with capture stopped is Connected.
    it('reports Connected when connected with capture stopped', () => {
        expect(deviceStatus(device({ connected: true }), session(stopped))).toEqual({ tone: 'ok', kind: 'connected' })
    })

    // Property: Recovering is reachable even though the backend keeps `connected` true while recovering.
    it('reports Reconnecting for a recovering session although the device still counts as connected', () => {
        const status = deviceStatus(device({ connected: true }), session({ kind: 'recovering', reason: 'timeout' }))

        expect(status).toEqual({ tone: 'warn', kind: 'reconnecting' })
    })

    // Property: the session state only applies to the device it belongs to.
    it('does not borrow the running state of a session that belongs to another device', () => {
        const status = deviceStatus(device({ connected: true }), session(running, 'b2'))

        expect(status.kind).toBe('connected')
    })

    // Property: an unpaired device in reach asks for pairing in the warn (orange) tone, like "In use".
    it('reports Needs pairing for an unpaired device', () => {
        expect(deviceStatus(device({ needsPairing: true, discovered: true, paired: false }), null)).toEqual({
            tone: 'warn',
            kind: 'needsPairing'
        })
    })

    // Property: a device list row that needs pairing is warn, not moon, so the pairing state reads as attention.
    it('gives a device that needs pairing the warn tone', () => {
        expect(deviceStatus(device({ needsPairing: true }), null).tone).toBe('warn')
    })

    // Property: a connected device still reads as ok in the device list, even though the session pill shows info.
    it('keeps the ok tone for a connected device while the session summary is info', () => {
        const connected = device({ connected: true })

        expect(deviceStatus(connected, session(stopped)).tone).toBe('ok')
        expect(sessionSummary(session(stopped), [connected], []).tone).toBe('info')
    })

    // Property: a device serving another PC is flagged, not offered as free.
    it('reports In use for an active device this client is not connected to', () => {
        expect(deviceStatus(device({ active: true, discovered: true }), null)).toEqual({ tone: 'warn', kind: 'inUseElsewhere' })
    })

    // Property: a discovered idle device is available, in the info tone.
    it('reports Available for a discovered idle device', () => {
        expect(deviceStatus(device({ discovered: true }), null)).toEqual({ tone: 'info', kind: 'available' })
    })

    // Property: a device that nothing mentions is offline.
    it('reports Offline when nothing else applies', () => {
        expect(deviceStatus(device(), null)).toEqual({ tone: 'bad', kind: 'offline' })
    })

    // Property: the priority order puts pairing before another PC's claim.
    it('prefers Needs pairing over In use', () => {
        expect(deviceStatus(device({ needsPairing: true, active: true }), null).kind).toBe('needsPairing')
    })
})

describe('deviceStatus of unpaired devices', () => {
    // Property: a discovered device without a stored session reads as not paired, in the info tone.
    it('marks an unpaired discovered device as not paired', () => {
        expect(deviceStatus(device({ paired: false, discovered: true }), null)).toEqual({ tone: 'info', kind: 'notPaired' })
    })

    // Property: another PC holding the device matters more than our pairing state.
    it('keeps in use elsewhere for an unpaired busy device', () => {
        expect(deviceStatus(device({ paired: false, discovered: true, active: true }), null).kind).toBe('inUseElsewhere')
    })
})

describe('sessionSummary', () => {
    // Property: with no session the pill has nothing to name.
    it('has no device and no fps without a session', () => {
        expect(sessionSummary(null, [], [])).toEqual({ tone: 'neutral', name: null, stateKind: 'idle', fps: null })
    })

    // Property: fps is the rounded mean of the cameras' decoded frame rates, which the page's thinned pictures cannot give.
    it('rounds the mean decoded frame rate of the cameras while running', () => {
        const summary = sessionSummary(session(running), [device({ connected: true })], streams([30, 29, 30]))

        expect(summary).toEqual({ tone: 'ok', name: 'LunaTrack C5', stateKind: 'running', fps: 30 })
    })

    // Property: a camera the device left out of capture sends no frames by design, so it does not drag the mean down.
    it('averages only the cameras in capture', () => {
        const summary = sessionSummary(session(running), [device({ connected: true })], streams([30, 0, 28], [1]))

        expect(summary.fps).toBe(29)
    })

    // Property: with every camera left out there is no rate to show, not a misleading 0.
    it('has no fps when every camera is left out of capture', () => {
        const summary = sessionSummary(session(running), [device({ connected: true })], streams([0, 0, 0], [0, 1, 2]))

        expect(summary).toMatchObject({ stateKind: 'running', fps: null })
    })

    // Property: a frame rate is only meaningful while capture runs.
    it('has no fps unless capture runs', () => {
        const summary = sessionSummary(session(stopped), [device({ connected: true })], streams([30, 30, 30]))

        expect(summary).toMatchObject({ stateKind: 'connected', fps: null })
    })

    // Property: recovering is a warning, not an error.
    it('maps recovering to a warning', () => {
        const summary = sessionSummary(session({ kind: 'recovering', reason: 'x' }), [device()], streams([0, 0, 0]))

        expect(summary).toMatchObject({ tone: 'warn', stateKind: 'reconnecting' })
    })

    // Property: transitional states keep their own kinds.
    it('maps connecting and pairing to their own kinds', () => {
        expect(sessionSummary(session({ kind: 'connecting' }), [], []).stateKind).toBe('connecting')
        expect(sessionSummary(session({ kind: 'pairing' }), [], [])).toMatchObject({ tone: 'warn', stateKind: 'pairing' })
    })

    // Property: a discovered session has no session of its own, so the pill reads as not connected (idle, neutral).
    it('maps a discovered session to idle with the neutral tone', () => {
        expect(sessionSummary(session({ kind: 'discovered' }), [], [])).toMatchObject({ tone: 'neutral', stateKind: 'idle' })
    })

    // Property: a connected session that is not capturing is info (blue), not the running green.
    it('gives a connected, not running session the info tone', () => {
        expect(sessionSummary(session(stopped), [device({ connected: true })], [])).toMatchObject({
            tone: 'info',
            stateKind: 'connected'
        })
    })

    // Property: a takeover by another PC is told apart from a plain loss of the device.
    it('says in use elsewhere when an idle or offline session meets a device another PC took', () => {
        const taken = [device({ active: true, connected: false })]

        expect(sessionSummary(session({ kind: 'idle' }), taken, []).stateKind).toBe('inUseElsewhere')
        expect(sessionSummary(session({ kind: 'offline' }), taken, [])).toMatchObject({
            tone: 'warn',
            stateKind: 'inUseElsewhere'
        })
    })

    // Property: a session that another PC took over reads as in use elsewhere, whether or not a holder name is known.
    it('says in use elsewhere for a taken-over session', () => {
        expect(sessionSummary(session({ kind: 'takenOver', by: 'Desk PC' }), [device()], [])).toMatchObject({
            tone: 'warn',
            stateKind: 'inUseElsewhere'
        })
        expect(sessionSummary(session({ kind: 'takenOver', by: null }), [device()], []).stateKind).toBe('inUseElsewhere')
    })

    // Property: without a takeover, idle stays neutral and offline stays an error.
    it('keeps idle neutral and offline bad when the device is free', () => {
        expect(sessionSummary(session({ kind: 'idle' }), [device()], [])).toMatchObject({ tone: 'neutral', stateKind: 'idle' })
        expect(sessionSummary(session({ kind: 'offline' }), [device()], [])).toMatchObject({ tone: 'bad', stateKind: 'offline' })
    })

    // Property: the device list supplies the name when the session has none.
    it('falls back to the device list for the name', () => {
        const view: SessionView = { state: { kind: 'idle' }, deviceId: 'a1', deviceName: null, encrypted: false }

        expect(sessionSummary(view, [device({ name: 'Desk C5' })], []).name).toBe('Desk C5')
    })
})
