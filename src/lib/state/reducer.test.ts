import { describe, expect, it } from 'vitest'
import type { CaptureView, ClientEvent, DeviceView, SessionState, SessionView, StatsView } from '../api/types'
import { captureAvailability, EMPTY_SNAPSHOT, reduceClientEvent } from './reducer'

const device: DeviceView = {
    deviceId: '53494dc500000001',
    name: 'lunatrack-sim',
    addr: '127.0.0.1:47531',
    discovered: true,
    active: false,
    paired: true,
    connected: false,
    needsPairing: false,
    autoConnect: true,
    encryptData: true,
    encryptionRefused: false,
    lastSeenUnixMs: 1700000000000,
    inUseBy: null
}

const session: SessionView = {
    state: { kind: 'connected', capture: 'running', epoch: 3 },
    deviceId: device.deviceId,
    deviceName: device.name,
    encrypted: true
}

const stats: StatsView = {
    streams: [0, 1, 2].map(stream => ({
        stream,
        recordsPerS: 1,
        chunksLost: 0,
        duplicates: 0,
        stale: 0,
        framesDecoded: 5,
        framesDiscarded: 0,
        windowDecoded: 5,
        windowDiscarded: 0,
        decodeFps: 30,
        framesForwarded: 5,
        framesSuperseded: 0,
        excluded: false,
        excludedReason: null
    })),
    control: { pingRttMs: null, restarts: 0, lastRestartReason: null },
    badDatagrams: 0,
    foreignDatagrams: 0
}

describe('reduceClientEvent', () => {
    // Property: a devices event replaces only the device list.
    it('applies a devices event', () => {
        const event: ClientEvent = { type: 'devices', data: [device] }
        const next = reduceClientEvent(EMPTY_SNAPSHOT, event)

        expect(next.devices).toEqual([device])
        expect(next.session).toBeNull()
    })

    // Property: a session event replaces the session and keeps the rest.
    it('applies a session event', () => {
        const withDevices = reduceClientEvent(EMPTY_SNAPSHOT, { type: 'devices', data: [device] })
        const next = reduceClientEvent(withDevices, { type: 'session', data: session })

        expect(next.session).toEqual(session)
        expect(next.devices).toBe(withDevices.devices)
    })

    // Property: a stats event replaces the stats.
    it('applies a stats event', () => {
        expect(reduceClientEvent(EMPTY_SNAPSHOT, { type: 'stats', data: stats }).stats).toBe(stats)
    })

    // Property: log events append, and the log is bounded at 500 lines.
    it('appends log events with a bound', () => {
        let snapshot = EMPTY_SNAPSHOT
        for (let i = 0; i < 510; i++) {
            snapshot = reduceClientEvent(snapshot, { type: 'log', data: { tsUnixMs: i, level: 'warn', message: `m${i}` } })
        }

        expect(snapshot.log).toHaveLength(500)
        expect(snapshot.log[499].message).toBe('m509')
    })

    // Property: the documented JSON shapes (adjacent and internal tags) are accepted as typed values.
    it('handles events parsed from the documented JSON', () => {
        const json =
            '{"type":"session","data":{"state":{"kind":"recovering","reason":"LossTooHigh"},"deviceId":null,"deviceName":null}}'
        const next = reduceClientEvent(EMPTY_SNAPSHOT, JSON.parse(json) as ClientEvent)

        expect(next.session?.state).toEqual({ kind: 'recovering', reason: 'LossTooHigh' })
    })
})

describe('captureAvailability', () => {
    const connected = (capture: CaptureView): SessionState => ({ kind: 'connected', capture, epoch: null })

    // Property: nothing is enabled before the first snapshot or when not connected.
    it('disables everything unless connected', () => {
        const none = { start: false, stop: false, restart: false, status: false }

        expect(captureAvailability(null)).toEqual(none)
        expect(captureAvailability({ kind: 'idle' })).toEqual(none)
        expect(captureAvailability({ kind: 'recovering', reason: 'x' })).toEqual(none)
    })

    // Property: Start is offered only when capture is not active.
    it('offers Start when stopped or faulted', () => {
        expect(captureAvailability(connected('stopped')).start).toBe(true)
        expect(captureAvailability(connected('fault')).start).toBe(true)
        expect(captureAvailability(connected('running')).start).toBe(false)
    })

    // Property: Stop and Restart are offered while capturing.
    it('offers Stop and Restart when running', () => {
        expect(captureAvailability(connected('running'))).toEqual({ start: false, stop: true, restart: true, status: true })
    })
})
