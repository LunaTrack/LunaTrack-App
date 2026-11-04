/** What the settings panel shows: one camera, or the settings every camera shares. */
export type TargetKey = 'left' | 'right' | 'lower' | 'all'

/** The switch's segments, in order. The first three are cameras 0 to 2 in head order. */
export const TARGET_KEYS: readonly TargetKey[] = ['left', 'right', 'lower', 'all']

/**
 * The switch's key for a selection.
 *
 * @param selected The selected camera, or null when none is.
 */
export function targetKeyOf(selected: number | null): TargetKey {
    return selected === null ? 'all' : (TARGET_KEYS[selected] ?? 'all')
}

/**
 * The selection a switch key stands for. Anything that is not a camera key means no camera.
 *
 * @param key The switch's key.
 * @returns The camera, or null for Global.
 */
export function selectionOf(key: string): number | null {
    const index = TARGET_KEYS.indexOf(key as TargetKey)

    return index >= 0 && index < TARGET_KEYS.length - 1 ? index : null
}
