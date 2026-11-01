import { describe, expect, it } from 'vitest'
import { isInUseError } from './commands'

describe('isInUseError', () => {
    it('recognizes the backend IN_USE refusal only', () => {
        // The text of ClientError::InUse; the Rust test in crates/client/src/error.rs pins the same prefix.
        expect(isInUseError('device in use by "other-pc" (unverified)')).toBe(true)
        expect(isInUseError('handshake rejected: BAD_PROOF (bad proof)')).toBe(false)
        expect(isInUseError('no response from the device')).toBe(false)
        expect(isInUseError(null)).toBe(false)
    })
})
