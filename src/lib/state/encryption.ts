/** What choosing a policy takes: `DATA_ENCRYPTION` values 0 off, 1 allowed, 2 always. */
export type PolicyStep = 'none' | 'apply' | 'confirmOff' | 'confirmAllow'

/**
 * Decide how a change of the encryption policy goes. Lowering it asks first.
 *
 * @param next The chosen policy.
 * @param current The policy in effect.
 */
export function policyStep(next: number, current: number): PolicyStep {
    if (next === current) return 'none'
    if (next > current) return 'apply'

    return next === 0 ? 'confirmOff' : 'confirmAllow'
}

/**
 * Whether this PC could have encryption by asking for it. It stops asking when encryption is off, and another PC may
 * have turned it back on since.
 *
 * @param policy The policy in effect.
 * @param encryptData Whether this PC asks.
 */
export function couldAsk(policy: number, encryptData: boolean): boolean {
    return policy !== 0 && !encryptData
}
