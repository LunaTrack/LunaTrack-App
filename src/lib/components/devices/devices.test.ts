import { describe, expect, it } from 'vitest'
import type { DeviceView, SessionView } from '../../api/types'
import {
    firmwareShown,
    formatRelative,
    formShown,
    isFormTab,
    lastSeenMs,
    ownsSession,
    primaryAction,
    relativeBucket,
    resolveSelection,
    shortId
} from './devices'

const device = (deviceId: string, patch: Partial<DeviceView> = {}): DeviceView => ({
    deviceId,
    name: deviceId,
    addr: null,
    discovered: true,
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

describe('resolveSelection', () => {
    // Property: the user's pick survives list updates while the device is still listed.
    it('keeps a choice that is still in the list', () => {
        expect(resolveSelection([device('a'), device('b', { connected: true })], 'a')).toBe('a')
    })

    // Property: without a pick, the page opens on the device in use.
    it('defaults to the connected device', () => {
        expect(resolveSelection([device('a'), device('b', { connected: true })], null)).toBe('b')
    })

    // Property: with nothing connected the first device is shown, so the details panel is never empty while devices exist.
    it('defaults to the first device when none is connected', () => {
        expect(resolveSelection([device('a'), device('b')], null)).toBe('a')
    })

    // Property: a choice that disappeared is replaced by the default instead of pointing at nothing.
    it('replaces a choice that left the list', () => {
        expect(resolveSelection([device('a'), device('b', { connected: true })], 'gone')).toBe('b')
    })

    // Property: an empty list selects nothing.
    it('selects nothing without devices', () => {
        expect(resolveSelection([], 'a')).toBeNull()
    })
})

describe('lastSeenMs', () => {
    const now = 1_700_000_000_000
    const stale = now - 10 * 60_000

    // Property: a connected device is live, so it reads as seen now even though its stored time is old.
    it('is now while connected', () => {
        expect(lastSeenMs(device('a', { connected: true, lastSeenUnixMs: stale }), now)).toBe(now)
    })

    // Property: otherwise the stored time is shown as it is, including never.
    it('keeps the stored time when not connected', () => {
        expect(lastSeenMs(device('a', { lastSeenUnixMs: stale }), now)).toBe(stale)
        expect(lastSeenMs(device('a'), now)).toBeNull()
    })
})

describe('primaryAction', () => {
    // Property: a device that was never paired (or was forgotten) offers Pair even though no session was rejected.
    it('offers pairing for an unpaired device', () => {
        expect(primaryAction(device('a', { paired: false, needsPairing: false }))).toBe('pair')
    })

    // Property: a stored session the device rejected also leads to pairing.
    it('offers pairing when the stored session was rejected', () => {
        expect(primaryAction(device('a', { needsPairing: true }))).toBe('pair')
    })

    // Property: a paired device connects, and a connected one disconnects, whatever its pairing flags.
    it('connects a paired device and disconnects a connected one', () => {
        expect(primaryAction(device('a'))).toBe('connect')
        expect(primaryAction(device('a', { connected: true, needsPairing: true }))).toBe('disconnect')
    })
})

describe('shortId', () => {
    // Property: a card shows the first 8 hex digits only.
    it('keeps the first 8 characters', () => {
        expect(shortId('a1b2c3d4e5f60718')).toBe('a1b2c3d4')
    })
})

describe('relativeBucket', () => {
    const now = 1_000_000_000_000

    // Property: each distance lands in the largest unit that keeps the figure small.
    it.each([
        [10_000, 0, 'second'],
        [44_000, 0, 'second'],
        [60_000, -1, 'minute'],
        [30 * 60_000, -30, 'minute'],
        [2 * 3_600_000, -2, 'hour'],
        [3 * 86_400_000, -3, 'day']
    ])('buckets %i ms ago as %i %s', (ago, value, unit) => {
        expect(relativeBucket(now - ago, now)).toEqual({ value, unit })
    })

    // Property: a timestamp slightly in the future reads as "now", never as a future time.
    it('treats a future timestamp as now', () => {
        expect(relativeBucket(now + 5000, now)).toEqual({ value: 0, unit: 'second' })
    })
})

describe('formatRelative', () => {
    // Property: the text is produced by Intl in the requested locale.
    it('formats in words', () => {
        const now = 1_000_000_000_000

        expect(formatRelative(now - 5 * 60_000, now, 'en')).toBe('5 minutes ago')
        expect(formatRelative(now - 1000, now, 'en')).toBe('now')
    })
})

const sessionOf = (deviceId: string | null): SessionView => ({
    state: { kind: 'connected', capture: 'stopped', epoch: null },
    deviceId,
    deviceName: null,
    encrypted: true
})

describe('ownsSession', () => {
    // Property: only the device the session names owns it, so another selected device never shows its data.
    it('belongs to the session device alone', () => {
        expect(ownsSession(sessionOf('a'), 'a')).toBe(true)
        expect(ownsSession(sessionOf('a'), 'b')).toBe(false)
    })

    // Property: without a session, or one without a device, nothing is owned.
    it('is false without a session device', () => {
        expect(ownsSession(null, 'a')).toBe(false)
        expect(ownsSession(sessionOf(null), 'a')).toBe(false)
    })
})

describe('formShown', () => {
    const base = { owns: true, capture: null, encryptionPending: false, sessionKind: undefined } as const

    // Property: a connected session shows the form.
    it('shows while connected', () => {
        expect(formShown({ ...base, capture: 'stopped' })).toBe(true)
    })

    // Property: a connection on its way back keeps the form, so the page does not jump.
    it('keeps the form while connecting, recovering or changing the encryption policy', () => {
        expect(formShown({ ...base, sessionKind: 'connecting' })).toBe(true)
        expect(formShown({ ...base, sessionKind: 'recovering' })).toBe(true)
        expect(formShown({ ...base, encryptionPending: true })).toBe(true)
    })

    // Property: a session that is gone shows the note instead.
    it('hides the form when nothing is connected', () => {
        expect(formShown({ ...base, sessionKind: 'offline' })).toBe(false)
        expect(formShown({ ...base, sessionKind: 'takenOver' })).toBe(false)
    })

    // Property: another device's header never shows the session device's form, whatever state the session is in.
    it('never shows for a device that does not own the session', () => {
        expect(formShown({ ...base, owns: false, capture: 'running', encryptionPending: true })).toBe(false)
    })
})

describe('firmwareShown', () => {
    const base = { selected: 'a', session: 'a', updateDevice: null, connected: true, updating: false }

    // Property: the session device offers the update while connected.
    it('shows for the connected session device', () => {
        expect(firmwareShown(base)).toBe(true)
    })

    // Property: an update outlives the connection, which drops while the device restarts.
    it('keeps showing an update phase while the connection is away', () => {
        expect(firmwareShown({ ...base, connected: false, updating: true })).toBe(true)
        expect(firmwareShown({ ...base, connected: false })).toBe(false)
    })

    // Property: another device never shows the session device's update, running or not.
    it('does not show another device the update', () => {
        expect(firmwareShown({ ...base, selected: 'b' })).toBe(false)
        expect(firmwareShown({ ...base, selected: 'b', updating: true })).toBe(false)
    })

    // Property: with no session device, the device the update began on keeps its outcome readable.
    it('follows the device the update began on when the session has none', () => {
        const none = { ...base, session: null, connected: false, updating: true }

        expect(firmwareShown({ ...none, updateDevice: 'a' })).toBe(true)
        expect(firmwareShown({ ...none, updateDevice: 'b' })).toBe(false)
    })

    // Property: an outcome with no known device is shown rather than lost; without a phase nothing shows.
    it('shows an outcome of unknown origin, and nothing when idle', () => {
        const none = { ...base, session: null, connected: false }

        expect(firmwareShown({ ...none, updating: true })).toBe(true)
        expect(firmwareShown(none)).toBe(false)
    })
})

describe('isFormTab', () => {
    it('names the two tabs that share the parameter form', () => {
        // Moving between them keeps the edits in view, so only leaving both asks about them.
        expect(['overview', 'status', 'configuration', 'network', 'firmware', 'sessions'].filter(isFormTab)).toEqual([
            'configuration',
            'network'
        ])
    })
})
