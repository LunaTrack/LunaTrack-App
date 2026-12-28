import { describe, expect, it } from 'vitest'
import type { DeviceView } from '../api/types'
import { SETUP_PAGES, SETUP_STEP, setupPageOf, trackersOnNetwork } from './setup'
import { TUTORIAL_STEPS } from './steps'

const device = (deviceId: string, patch: Partial<DeviceView>) =>
    ({ deviceId, discovered: false, connected: false, paired: false, ...patch }) as DeviceView

describe('SETUP_PAGES', () => {
    it('ends with the page that looks for the tracker', () => {
        // The last page is the only one with something to wait for, and its button leaves the guide.
        expect(setupPageOf('find')).toBe(SETUP_PAGES.length - 1)
        expect(setupPageOf('power')).toBe(0)
    })

    it('has a step name of its own in the settings', () => {
        // Otherwise the guide would open again whenever the window is at that step.
        expect(TUTORIAL_STEPS.map(step => step.id)).not.toContain(SETUP_STEP)
    })
})

describe('trackersOnNetwork', () => {
    it('leaves out a tracker that is only remembered', () => {
        // A paired tracker stays listed while it is off, which must not read as "found".
        const devices = [device('a', { paired: true }), device('b', { discovered: true }), device('c', { connected: true })]

        expect(trackersOnNetwork(devices).map(each => each.deviceId)).toEqual(['b', 'c'])
    })
})
