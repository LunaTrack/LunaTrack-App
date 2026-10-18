import { describe, expect, it } from 'vitest'
import { RateMeter } from './rate'

describe('RateMeter', () => {
    // Property: the rate is events per second over the closed window.
    it('reports events per second', () => {
        const meter = new RateMeter(0)
        for (let i = 0; i < 30; i++) meter.tick()

        expect(meter.sample(2000)).toBe(15)
    })

    // Property: sampling starts a fresh window.
    it('resets after each sample', () => {
        const meter = new RateMeter(0)
        meter.tick()
        meter.sample(1000)

        expect(meter.sample(2000)).toBe(0)
    })

    // Property: a zero-length window yields 0, not NaN or Infinity.
    it('returns 0 for an empty window', () => {
        const meter = new RateMeter(5)
        meter.tick()

        expect(meter.sample(5)).toBe(0)
    })
})
