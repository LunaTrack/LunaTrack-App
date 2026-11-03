import { describe, expect, it } from 'vitest'
import { couldAsk, policyBlock, policyStep } from './encryption'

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

describe('policyBlock', () => {
    const free = { policy: 1, pending: false, updating: false, connected: true }

    // Property: the control is free only when all of its conditions hold.
    it('leaves a read policy on a quiet connection free', () => {
        expect(policyBlock(free)).toBeNull()
        expect(policyBlock({ ...free, policy: 0 })).toBeNull()
    })

    // Property: each condition that disables the control is named, so a stuck control says what holds it.
    it('names each reason', () => {
        expect(policyBlock({ ...free, updating: true })).toBe('updating')
        expect(policyBlock({ ...free, pending: true })).toBe('changing')
        expect(policyBlock({ ...free, connected: false })).toBe('connection')
        expect(policyBlock({ ...free, policy: null })).toBe('unread')
    })

    // Property: a change replaces the connection, which must read as the change and not as a lost connection.
    it('prefers a running change over the connection it replaces', () => {
        expect(policyBlock({ ...free, pending: true, connected: false })).toBe('changing')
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
