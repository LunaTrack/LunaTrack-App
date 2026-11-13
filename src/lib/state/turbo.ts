/** Highest frame rate target without the unlock. */
export const FPS_LOCKED_MAX = 60

/** Lowest turbo frame rate target. */
export const FPS_MIN = 30

/** Highest frame rate target the device takes at all. */
export const FPS_LIMIT = 200

/** The targets with a segment of their own; 0 is Standard, which is no turbo target. */
export const FPS_PRESETS: readonly number[] = [30, 45, 60]

/** Value of the segment for a target of the user's own choice. */
export const FPS_CUSTOM = 'custom'

/** The key of the acknowledged turbo warning. */
const ACKNOWLEDGED_KEY = 'lunatrack.turboAcknowledged'

/** The key of a camera's last custom target. */
const customKey = (camera: number) => `lunatrack.customFps.${camera}`

/**
 * The segment a `FPS_TARGET` belongs to.
 *
 * @param target The target; 0 is Standard.
 * @returns The target as text for a preset, or {@link FPS_CUSTOM}.
 */
export function fpsSegment(target: number): string {
    return target === 0 || FPS_PRESETS.includes(target) ? String(target) : FPS_CUSTOM
}

/**
 * The targets a custom value can take. Without the unlock the device stops at 60. With it the limit is what the camera
 * reaches, but never below 61, so the range does not collapse while the maximum is unknown.
 *
 * @param unlocked Whether `FPS_UNLOCK` is on.
 * @param rateMax \`FRAME_RATE_MAX\`, in 1/100 fps; 0 while unknown.
 */
export function customFpsRange(unlocked: boolean, rateMax: number): { min: number; max: number } {
    if (!unlocked) return { min: FPS_MIN, max: FPS_LOCKED_MAX }

    return { min: FPS_MIN, max: Math.max(FPS_LOCKED_MAX + 1, Math.min(FPS_LIMIT, Math.floor(rateMax / 100))) }
}

/**
 * Where a custom value starts when Custom is picked: the one last used on that camera, else the current target, else 50.
 *
 * @param remembered The camera's last custom target, if any.
 * @param target The current `FPS_TARGET`.
 * @param range What a custom value may be.
 */
export function customFpsSeed(remembered: number | null, target: number, range: { min: number; max: number }): number {
    const seed = remembered ?? (target >= FPS_MIN ? target : 50)

    return Math.min(range.max, Math.max(range.min, Math.round(seed)))
}

/** The browser's storage, or null where there is none or it refuses (private windows, blocked site data). */
function storage(): Storage | null {
    try {
        return globalThis.localStorage ?? null
    } catch {
        return null
    }
}

/** Whether the user has already read the warning of turbo mode on this PC. */
export function turboAcknowledged(): boolean {
    try {
        return storage()?.getItem(ACKNOWLEDGED_KEY) === '1'
    } catch {
        return false
    }
}

/** Remember that the user has read the warning of turbo mode. */
export function acknowledgeTurbo(): void {
    try {
        storage()?.setItem(ACKNOWLEDGED_KEY, '1')
    } catch {
        // Without storage the warning shows again next time, which is the safe side.
    }
}

/**
 * The custom target last used on a camera.
 *
 * @param camera Camera 0 to 2.
 * @returns The target, or null if none is remembered.
 */
export function lastCustomFps(camera: number): number | null {
    try {
        const value = Number(storage()?.getItem(customKey(camera)))

        return Number.isInteger(value) && value >= FPS_MIN && value <= FPS_LIMIT ? value : null
    } catch {
        return null
    }
}

/**
 * Remember a camera's custom target for the next time Custom is picked.
 *
 * @param camera Camera 0 to 2.
 * @param fps The target.
 */
export function rememberCustomFps(camera: number, fps: number): void {
    try {
        storage()?.setItem(customKey(camera), String(fps))
    } catch {
        // A target that is not remembered only costs the next pick a default.
    }
}
