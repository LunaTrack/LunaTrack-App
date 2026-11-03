import { setEncryptionPolicy } from '../api/commands'
import type { PolicyOutcome } from '../api/types'
import { Action } from './action.svelte'
import { client } from './client.svelte'
import { captureOf } from './config'
import { config } from './config.svelte'

/** A change of the encryption policy. It lives outside the page, whose form goes away while the connection is replaced. */
class EncryptionStore {
    private readonly action = new Action()

    // What the last change was about: another device must not show its result.
    private deviceId = $state<string | null>(null)
    private outcome = $state.raw<PolicyOutcome | null>(null)

    get pending(): boolean {
        return this.action.pending
    }

    /** How the last change on `deviceId` ended, if it was not a refusal. */
    outcomeOf(deviceId: string | null): PolicyOutcome | null {
        return this.deviceId === deviceId ? this.outcome : null
    }

    /** Why the last change on `deviceId` failed. */
    errorOf(deviceId: string | null): string | null {
        return this.deviceId === deviceId ? this.action.error : null
    }

    /** Why the last change failed, whichever device it was on. */
    get failure(): string | null {
        return this.action.error
    }

    /** Why the connection did not come back after the last change, whichever device it was on. */
    get reconnectFailure(): string | null {
        return this.outcome?.reconnectError ?? null
    }

    /** Forget the last change, whose words are out of date once a connection is up. */
    clear(): void {
        if (this.action.pending) return

        this.outcome = null
        this.action.error = null
    }

    /**
     * Set and save the policy of the connected device.
     *
     * @param deviceId The connected device.
     * @param policy The new policy.
     * @param loweringConfirmed The user agreed to lowering it.
     */
    async apply(deviceId: string, policy: number, loweringConfirmed = false): Promise<void> {
        this.deviceId = deviceId
        this.outcome = null
        this.outcome = (await this.action.run(() => setEncryptionPolicy(policy, loweringConfirmed))) ?? null

        // A failure can leave any value behind. While the connection is away, coming back reloads the form anyway.
        if (captureOf(client.session) !== null) await config.device.load()
    }
}

/** Changes of the encryption policy, one at a time. */
export const encryption = new EncryptionStore()
