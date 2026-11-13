import type { CaptureView, ConfigError, ConfigItem, ConfigScalar, SessionView } from '../api/types'

/** Target of a global parameter. */
export const TARGET_GLOBAL = 0xff

/** Target of a string parameter. */
export const TARGET_STRING = 0xfe

/** `param` value meaning every parameter of a target. */
export const PARAM_WILDCARD = 0xff

/**
 * The capture state, while connected.
 *
 * @param session The session, or null before the first snapshot.
 * @returns The state, or null when no connection can take a configure request.
 */
export function captureOf(session: SessionView | null): CaptureView | null {
    return session?.state.kind === 'connected' ? session.state.capture : null
}

/** Values by {@link configKey}. */
export type ConfigValues = ReadonlyMap<number, ConfigScalar>

/**
 * The map key of one value.
 *
 * @param param Parameter number.
 * @param target Camera index, or the global or string target.
 */
export function configKey(param: number, target: number): number {
    return param * 256 + target
}

/**
 * A copy of `values` with `items` taken over.
 *
 * @param values The values so far.
 * @param items The values a reply gave.
 */
export function mergeItems(values: ConfigValues, items: readonly ConfigItem[]): ConfigValues {
    const next = new Map(values)

    for (const item of items) next.set(configKey(item.param, item.target), item.value)

    return next
}

/**
 * What a failed request means for the values shown. A refusal changed nothing, so the last confirmed values still hold;
 * after `FAILED` or `TIMEOUT` some entries may have applied, so only the device knows.
 *
 * @param reason The `reason` of the error.
 */
export function failureAction(reason: string): 'revert' | 'reload' {
    return reason === 'FAILED' || reason === 'TIMEOUT' ? 'reload' : 'revert'
}

/**
 * The key of the entry a refusal names.
 *
 * @param items The entries as sent.
 * @param error The refusal.
 * @returns The key, or null if the error names none.
 */
export function offendingKey(items: readonly ConfigItem[], error: ConfigError): number | null {
    const item = error.detail === null ? undefined : items[error.detail]

    return item ? configKey(item.param, item.target) : null
}

/**
 * Sends the newest values with one request in flight. Values for one key that arrive during a request replace each
 * other, so a dragged slider sends its first value and then whatever is newest, and keys that do not compete all go out.
 */
export class LatestSender<V> {
    private pending = new Map<number, V>()
    private running: Promise<void> | null = null

    /** @param deliver Sends one batch; its rejection is the caller's to handle before it settles. */
    constructor(private readonly deliver: (batch: V[]) => Promise<void>) {}

    /**
     * Queue values and start sending if nothing is in flight.
     *
     * @param batch Values by key.
     */
    send(batch: ReadonlyMap<number, V>): void {
        for (const [key, value] of batch) this.pending.set(key, value)

        if (this.pending.size === 0) return

        this.running ??= this.drain()
    }

    /** Whether a queued value is still to go out for `key`. */
    isQueued(key: number): boolean {
        return this.pending.has(key)
    }

    /** Resolves once everything queued so far has gone out. */
    async settled(): Promise<void> {
        while (this.running !== null) await this.running
    }

    private async drain(): Promise<void> {
        while (this.pending.size > 0) {
            const batch = [...this.pending.values()]
            this.pending.clear()

            await this.deliver(batch)
        }

        this.running = null
    }
}

/** Sensor area the crop window moves in, in pixels. */
export interface RoiArea {
    width: number
    height: number
    maxX: number
    maxY: number
}

/** Side of the crop window. */
export const ROI_SIDE = 224

/**
 * The area of a scale: 0 is the subsampled 320 × 240 view, 1 the full 640 × 480 one.
 *
 * @param scale `ROI_SCALE`.
 */
export function roiArea(scale: number): RoiArea {
    const width = scale === 0 ? 320 : 640
    const height = scale === 0 ? 240 : 480

    return { width, height, maxX: width - ROI_SIDE, maxY: height - ROI_SIDE }
}

/**
 * The centred window of a scale.
 *
 * @param scale `ROI_SCALE`.
 */
export function roiCentre(scale: number): { x: number; y: number } {
    const { maxX, maxY } = roiArea(scale)

    return { x: maxX / 2, y: maxY / 2 }
}

/**
 * Keep a window inside its area, on whole pixels.
 *
 * @param scale `ROI_SCALE`.
 * @param x Requested left column.
 * @param y Requested top row.
 */
export function clampRoi(scale: number, x: number, y: number): { x: number; y: number } {
    const { maxX, maxY } = roiArea(scale)

    return {
        x: Math.round(Math.min(maxX, Math.max(0, x))),
        y: Math.round(Math.min(maxY, Math.max(0, y)))
    }
}

/** Highest window top while the sensor skips every other row (`READOUT_MODE` 2). */
export const ROI_SKIP_ROWS_MAX_Y = 12

/**
 * A window top as the sensor takes it while it skips every other row: up to 12, on an even row.
 *
 * @param y Requested top row.
 */
export function skipRowsY(y: number): number {
    const limited = Math.min(ROI_SKIP_ROWS_MAX_Y, y)

    return limited - (limited % 2)
}

/** One sensor register access, as `RAW_REG` packs it. */
export interface RawRegister {
    page: number
    register: number
    value: number
}

/** Pack a register access into a `RAW_REG` value: bit 16 page, bits 15–8 register, bits 7–0 value. */
export function packRawReg({ page, register, value }: RawRegister): number {
    return (page << 16) | (register << 8) | value
}

/** The value byte of a `RAW_REG` reply. */
export function rawRegValue(packed: number): number {
    return packed & 0xff
}
