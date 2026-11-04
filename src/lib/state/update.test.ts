import { describe, expect, it } from 'vitest'
import { formatUptime, releaseOf, updateActive, updateCancellable, updateOutcome, updateShare, updateWarning } from './update'

describe('releaseOf', () => {
    it('takes the numbers before the build part', () => {
        expect(releaseOf('1.2.0+g1a2b3c4.3fa81c02')).toEqual([1, 2, 0])
        expect(releaseOf('1.2.0.3fa81c02')).toEqual([1, 2, 0])
    })

    it('admits a version with no release number', () => {
        expect(releaseOf('g1a2b3c4-dirty.3fa81c02')).toBeNull()
    })
})

describe('updateWarning', () => {
    const running = '1.2.0+gaaaaaaa.11111111'

    it('points out the same build', () => {
        expect(updateWarning(running, running)).toBe('sameBuild')
    })

    it('points out an older release, comparing numbers and not text', () => {
        expect(updateWarning('1.1.9+gbbbbbbb.22222222', running)).toBe('olderRelease')
        expect(updateWarning('1.2.0+gbbbbbbb.22222222', '1.10.0+gaaaaaaa.11111111')).toBe('olderRelease')
    })

    it('stays quiet about a newer release and about two builds of one release', () => {
        expect(updateWarning('1.3.0+gbbbbbbb.22222222', running)).toBeNull()
        expect(updateWarning('1.10.0+gbbbbbbb.22222222', running)).toBeNull()
        expect(updateWarning('1.2.0+gbbbbbbb.22222222', running)).toBeNull()
    })

    it('stays quiet when a release number is missing', () => {
        expect(updateWarning('custom.22222222', running)).toBeNull()
    })
})

describe('update phases', () => {
    it('counts everything before a verdict as active', () => {
        expect(updateActive(null)).toBe(false)
        expect(updateActive({ kind: 'restarting' })).toBe(true)
        expect(updateActive({ kind: 'selfTest' })).toBe(true)
        expect(updateActive({ kind: 'noOutcome' })).toBe(false)
        expect(updateActive({ kind: 'cancelled' })).toBe(false)
    })

    it('names an outcome only for a finished update the user did not cancel', () => {
        expect(updateOutcome({ kind: 'confirmed', before: 'a', after: 'b' })).toBe('success')
        expect(updateOutcome({ kind: 'rolledBack', error: 1, detail: 0 })).toBe('failure')
        expect(updateOutcome({ kind: 'failed', error: null, reason: null, text: 'x' })).toBe('failure')
        expect(updateOutcome({ kind: 'held' })).toBe('unfinished')
        expect(updateOutcome({ kind: 'noOutcome' })).toBe('unfinished')
        expect(updateOutcome({ kind: 'cancelled' })).toBeNull()
        expect(updateOutcome({ kind: 'selfTest' })).toBeNull()
        expect(updateOutcome(null)).toBeNull()
    })

    it('offers Cancel only while the image is on its way', () => {
        expect(updateCancellable({ kind: 'receiving', received: 1, total: 2 })).toBe(true)
        expect(updateCancellable({ kind: 'verifying' })).toBe(false)
        expect(updateCancellable({ kind: 'restarting' })).toBe(false)
    })

    it('gives a share only while receiving', () => {
        expect(updateShare({ kind: 'receiving', received: 1, total: 4 })).toBe(0.25)
        expect(updateShare({ kind: 'receiving', received: 0, total: 0 })).toBeNull()
        expect(updateShare({ kind: 'verifying' })).toBeNull()
    })
})

describe('formatUptime', () => {
    it('leaves out days until there are some', () => {
        expect(formatUptime(3725)).toBe('1h 2m 5s')
        expect(formatUptime(90061)).toBe('1d 1h 1m 1s')
    })
})
