import { describe, expect, it } from 'vitest'
import type { DeviceView } from '../../api/types'
import { formatRelative, lastSeenMs, primaryAction, relativeBucket, resolveSelection, shortId } from './devices'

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
