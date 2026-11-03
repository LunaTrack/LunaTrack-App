import { describe, expect, it } from 'vitest'
import { couldAsk, policyStep } from './encryption'

describe('policyStep', () => {
    it('applies a raise at once', () => {
        expect(policyStep(1, 0)).toBe('apply')
        expect(policyStep(2, 0)).toBe('apply')
        expect(policyStep(2, 1)).toBe('apply')
    })

    it('asks before lowering, in words that fit the new policy', () => {
        expect(policyStep(0, 1)).toBe('confirmOff')
        expect(policyStep(0, 2)).toBe('confirmOff')
        expect(policyStep(1, 2)).toBe('confirmAllow')
    })

    it('has nothing to do for the policy in effect', () => {
        expect(policyStep(1, 1)).toBe('none')
    })
})

describe('couldAsk', () => {
    it('offers asking only when the device would encrypt and this PC does not ask', () => {
        expect(couldAsk(1, false)).toBe(true)
        expect(couldAsk(2, false)).toBe(true)
        expect(couldAsk(0, false)).toBe(false)
        expect(couldAsk(1, true)).toBe(false)
    })
})
