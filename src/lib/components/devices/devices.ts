import type { DeviceView } from '../../api/types'

/** A time distance in the unit that reads best, for `Intl.RelativeTimeFormat`. */
export interface RelativeBucket {
    /** Negative for the past. */
    value: number
    unit: Intl.RelativeTimeFormatUnit
}

/**
 * Pick the device to show in the details panel.
 *
 * @param devices All devices.
 * @param chosen The device the user picked, if any.
 * @returns The choice while it still exists, otherwise the connected device, otherwise the first one.
 */
export function resolveSelection(devices: readonly DeviceView[], chosen: string | null): string | null {
    if (chosen !== null && devices.some(d => d.deviceId === chosen)) return chosen

    return (devices.find(d => d.connected) ?? devices[0])?.deviceId ?? null
}

/** The main action of the device panel. */
export type PrimaryAction = 'disconnect' | 'pair' | 'connect'

/**
 * Pick the main action for a device.
 *
 * @param device The device.
 * @returns Disconnect while connected; Pair when there is no usable stored session (never paired, forgotten,
 *   or rejected); Connect otherwise.
 */
export function primaryAction(device: DeviceView): PrimaryAction {
    if (device.connected) return 'disconnect'

    // `needsPairing` only marks a stored session the device rejected; a device without one needs pairing too.
    if (!device.paired || device.needsPairing) return 'pair'

    return 'connect'
}

/** The first 8 hex digits of a device id, enough to tell devices apart on a card. */
export function shortId(deviceId: string): string {
    return deviceId.slice(0, 8)
}

/**
 * Express how long ago something happened in a coarse unit.
 *
 * @param thenMs Unix time of the event in milliseconds.
 * @param nowMs Current Unix time in milliseconds.
 */
export function relativeBucket(thenMs: number, nowMs: number): RelativeBucket {
    // A clock that runs slightly behind the device must not produce "in 3 seconds".
    const seconds = Math.max(0, Math.round((nowMs - thenMs) / 1000))

    // Under 45 seconds the exact figure is noise: say "now".
    if (seconds < 45) return { value: 0, unit: 'second' }

    const minutes = Math.round(seconds / 60)
    if (minutes < 60) return { value: -minutes, unit: 'minute' }

    const hours = Math.round(minutes / 60)
    if (hours < 24) return { value: -hours, unit: 'hour' }

    return { value: -Math.round(hours / 24), unit: 'day' }
}

/**
 * When the device was last heard from, for display.
 *
 * @param device The device.
 * @param nowMs Current Unix time in milliseconds.
 * @returns Now for a connected device, whose stored time only updates on discovery; otherwise the stored time, or null.
 */
export function lastSeenMs(device: DeviceView, nowMs: number): number | null {
    return device.connected ? nowMs : device.lastSeenUnixMs
}

/**
 * Format a past time in words, such as "5 minutes ago".
 *
 * @param thenMs Unix time of the event in milliseconds.
 * @param nowMs Current Unix time in milliseconds.
 * @param locale Language of the text.
 */
export function formatRelative(thenMs: number, nowMs: number, locale: string): string {
    const { value, unit } = relativeBucket(thenMs, nowMs)

    return new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(value, unit)
}
