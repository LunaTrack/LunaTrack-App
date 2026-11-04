import type { UpdatePhase } from '../api/types'

/** What to point out about an image before it is installed. Never blocks. */
export type UpdateWarning = 'sameBuild' | 'olderRelease'

/** How a finished update ended. Unfinished means the device may still install it or has not said. */
export type UpdateOutcome = 'success' | 'failure' | 'unfinished'

/**
 * The release number of a C5 identity such as `1.2.0+g1a2b3c4.3fa81c02`.
 *
 * @param identity The identity.
 * @returns Its numbers, or null when it has no release number to compare.
 */
export function releaseOf(identity: string): number[] | null {
    // The part before `+`; an identity without a build part still ends in its hash.
    const release = identity.includes('+') ? identity.split('+')[0] : identity.replace(/\.[0-9a-f]{8}$/, '')

    return /^\d+(\.\d+)*$/.test(release) ? release.split('.').map(Number) : null
}

/**
 * Compare an image with what runs. Two builds of one release cannot be ordered, so they get no warning.
 *
 * @param image Identity of the image.
 * @param running Identity of the running firmware.
 */
export function updateWarning(image: string, running: string): UpdateWarning | null {
    if (image === running) return 'sameBuild'

    const [next, current] = [releaseOf(image), releaseOf(running)]

    if (next === null || current === null) return null

    for (let index = 0; index < Math.max(next.length, current.length); index++) {
        const difference = (next[index] ?? 0) - (current[index] ?? 0)

        if (difference !== 0) return difference < 0 ? 'olderRelease' : null
    }

    return null
}

/**
 * Whether an update in this phase is still going.
 *
 * @param phase The phase, null before any update.
 */
export function updateActive(phase: UpdatePhase | null): boolean {
    return phase !== null && ['sending', 'receiving', 'verifying', 'restarting', 'selfTest'].includes(phase.kind)
}

/**
 * How a finished update ended, or null while it runs and after a cancel, which the user already knows about.
 *
 * @param phase The phase, null before any update.
 */
export function updateOutcome(phase: UpdatePhase | null): UpdateOutcome | null {
    switch (phase?.kind) {
        case 'confirmed':
            return 'success'
        case 'rolledBack':
        case 'failed':
            return 'failure'
        case 'held':
        case 'noOutcome':
            return 'unfinished'
        default:
            return null
    }
}

/**
 * Whether Cancel can still do anything: once the image is checked, the device keeps it.
 *
 * @param phase The phase, null before any update.
 */
export function updateCancellable(phase: UpdatePhase | null): boolean {
    return phase?.kind === 'sending' || phase?.kind === 'receiving'
}

/**
 * The share of the image received, 0 to 1, or null when there is no such figure.
 *
 * @param phase The phase, null before any update.
 */
export function updateShare(phase: UpdatePhase | null): number | null {
    if (phase?.kind !== 'receiving' || phase.total === 0) return null

    return Math.min(phase.received / phase.total, 1)
}

/**
 * Text for a device uptime.
 *
 * @param seconds The uptime.
 */
export function formatUptime(seconds: number): string {
    const [days, hours, minutes] = [Math.floor(seconds / 86400), Math.floor(seconds / 3600) % 24, Math.floor(seconds / 60) % 60]

    return `${days > 0 ? `${days}d ` : ''}${hours}h ${minutes}m ${seconds % 60}s`
}
