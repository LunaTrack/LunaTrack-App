import type {
    Action,
    AdvancedSnapshot,
    AutoMethod,
    AxisParams,
    Calibration,
    CalibrationEdit,
    DivergenceClamp,
    Domain,
    EyeSettings,
    FilterSettings,
    Global,
    Item,
    ItemCalib,
    JobKind,
    Layout,
    MaxDivergence,
    SideCalib,
    UnavailableAction
} from '../api/types'

/** Bounds of a domain: unit is [0, 1], signed is [-1, 1]. */
export function domainRange(domain: Domain): [number, number] {
    return domain === 'unit' ? [0, 1] : [-1, 1]
}

/** Engine-wide settings of a fresh install (mirrors `Global::default` in crates/calib). */
export const DEFAULT_GLOBAL: Global = {
    engineRateHz: 60,
    filterDefaults: { mode: 'smooth', tuning: { kind: 'strength', value: 0.5 } },
    recenterDelaySec: 5,
    autoCalibrateSec: 20
}

/** Eye settings of a fresh install (mirrors `EyeSettings::default` in crates/calib). */
export const DEFAULT_EYE: EyeSettings = {
    gazeMode: 'independent',
    dominantEye: 'left',
    divergenceClamp: { enabled: true, maxConvergeX: 0.1, maxGapY: 0.1 },
    gazeFullScaleDeg: 30,
    widen: false,
    widenDeadZone: 0.25
}

/** Range of the gaze full scale, in degrees (mirrors `GAZE_FULL_SCALE_RANGE` in crates/calib). */
export const GAZE_FULL_SCALE_RANGE: [number, number] = [10, 60]

/** Range of the widen dead zone, as a share of the open-to-wide span (mirrors `WIDEN_DEAD_ZONE_RANGE` in crates/calib). */
export const WIDEN_DEAD_ZONE_RANGE: [number, number] = [0, 0.8]

/** Max divergence of a fresh item: off, at 0.3 (mirrors `MaxDivergence::default` in crates/calib). */
export const DEFAULT_MAX_DIVERGENCE: MaxDivergence = { enabled: false, value: 0.3 }

/** Range of the divergence clamp values. */
const CLAMP_RANGE: [number, number] = [0, 2]

/** Range of a max divergence value. */
const MAX_DIVERGENCE_RANGE: [number, number] = [0.05, 2]

/**
 * A number in range, or the fallback when it is not finite. The backend normalizes edits the same way.
 *
 * @param value The number as sent.
 * @param range Lower and upper bound.
 * @param fallback Used for NaN and the infinities.
 */
function inRange(value: number, [lo, hi]: [number, number], fallback: number): number {
    return Number.isFinite(value) ? Math.min(hi, Math.max(lo, value)) : fallback
}

/**
 * Eye settings as the backend stores them: the two divergence limits clamped into range.
 *
 * @param eye The settings as edited.
 */
export function normalizeEye(eye: EyeSettings): EyeSettings {
    const clampSettings: DivergenceClamp = {
        enabled: eye.divergenceClamp.enabled,
        maxConvergeX: inRange(eye.divergenceClamp.maxConvergeX, CLAMP_RANGE, DEFAULT_EYE.divergenceClamp.maxConvergeX),
        maxGapY: inRange(eye.divergenceClamp.maxGapY, CLAMP_RANGE, DEFAULT_EYE.divergenceClamp.maxGapY)
    }

    return {
        ...eye,
        divergenceClamp: clampSettings,
        gazeFullScaleDeg: inRange(eye.gazeFullScaleDeg, GAZE_FULL_SCALE_RANGE, DEFAULT_EYE.gazeFullScaleDeg),
        // Settings saved before the widen existed lack both fields.
        widen: eye.widen ?? DEFAULT_EYE.widen,
        widenDeadZone: inRange(eye.widenDeadZone ?? NaN, WIDEN_DEAD_ZONE_RANGE, DEFAULT_EYE.widenDeadZone)
    }
}

/**
 * Max divergence as the backend stores it: the value clamped into range.
 *
 * @param maxDivergence The setting as edited.
 */
export function normalizeMaxDivergence(maxDivergence: MaxDivergence): MaxDivergence {
    return {
        enabled: maxDivergence.enabled,
        value: inRange(maxDivergence.value, MAX_DIVERGENCE_RANGE, DEFAULT_MAX_DIVERGENCE.value)
    }
}

/**
 * Whether an item can hold a max divergence: only items with L/R sync, and never the gaze, whose eyes
 * are already kept apart by the gaze mode.
 *
 * @param item The item of the layout; undefined when the layout is not loaded.
 */
export function hasMaxDivergence(item: Item | undefined): boolean {
    return item !== undefined && item.id !== 'gaze' && item.lrSync
}

/**
 * The identity calibration of an axis (mirrors `AxisParams::default_for` in crates/calib).
 *
 * @param domain Value range of the axis.
 */
export function defaultAxisParams(domain: Domain): AxisParams {
    const [lo, hi] = domainRange(domain)

    return {
        filter: { mode: 'inherit', tuning: { kind: 'strength', value: 0.5 } },
        center: 0,
        range: [lo, hi],
        curve: [
            { x: lo, y: lo },
            { x: hi, y: hi }
        ],
        clamp: [lo, hi],
        symmetric: domain === 'signed'
    }
}

/**
 * What Advanced mode holds for an item, to bring back after a time on Simple. The curve is not in it: it does nothing
 * outside graph mode, so it simply stays in the calibration.
 *
 * @param item The item.
 * @param calib Its calibration.
 */
export function advancedSnapshot(item: Item, calib: ItemCalib | undefined): AdvancedSnapshot {
    const snapshot: AdvancedSnapshot = {}

    for (const side of item.sides) {
        const sideCalib = calib?.sides[side.id]

        if (!sideCalib) continue

        const axes: AdvancedSnapshot[string]['axes'] = {}

        for (const axis of item.axes) {
            const params = sideCalib.axes[axis.id]

            if (params) axes[axis.id] = { filter: params.filter, clamp: params.clamp }
        }

        snapshot[side.id] = { mode: sideCalib.mode, axes }
    }

    return snapshot
}

/**
 * What brings back a snapshot. The range stays as it is now: Simple mode edits it, and that edit is the user's latest.
 *
 * @param item The item.
 * @param calib Its calibration.
 * @param snapshot What Advanced held; without one there is nothing to bring back.
 * @returns The edits.
 */
export function restoreEdits(
    item: Item,
    calib: ItemCalib | undefined,
    snapshot: AdvancedSnapshot | undefined
): CalibrationEdit[] {
    const edits: CalibrationEdit[] = []

    for (const side of item.sides) {
        const sideCalib = calib?.sides[side.id]
        const saved = snapshot?.[side.id]

        if (!sideCalib || !saved) continue

        for (const axis of item.axes) {
            const params = sideCalib.axes[axis.id]
            const axisSaved = saved.axes[axis.id]

            if (params && axisSaved) {
                edits.push({ kind: 'axis', item: item.id, side: side.id, axis: axis.id, params: { ...params, ...axisSaved } })
            }
        }

        if (sideCalib.mode !== saved.mode) edits.push({ kind: 'mode', item: item.id, side: side.id, mode: saved.mode })
    }

    return edits
}

/**
 * What takes an item back to what Simple mode shows: a range for each axis, with no graph fit, custom filter or clamp.
 *
 * @param item The item.
 * @param calib Its calibration.
 * @returns The edits; none if the item holds nothing only Advanced can set.
 */
export function simpleEdits(item: Item, calib: ItemCalib | undefined): CalibrationEdit[] {
    const edits: CalibrationEdit[] = []

    for (const side of item.sides) {
        const sideCalib = calib?.sides[side.id]

        if (!sideCalib) continue

        for (const axis of item.axes) {
            const params = sideCalib.axes[axis.id]

            if (!params) continue

            const { filter, clamp } = defaultAxisParams(axis.domain)

            if (params.filter.mode !== filter.mode || params.clamp[0] !== clamp[0] || params.clamp[1] !== clamp[1]) {
                edits.push({ kind: 'axis', item: item.id, side: side.id, axis: axis.id, params: { ...params, filter, clamp } })
            }
        }

        if (sideCalib.mode !== 'simple') edits.push({ kind: 'mode', item: item.id, side: side.id, mode: 'simple' })
    }

    return edits
}

/**
 * A default calibration that is complete for a layout (what the backend returns on a fresh install).
 *
 * @param layout The layout to cover.
 */
export function defaultCalibration(layout: Layout): Calibration {
    const items: Record<string, ItemCalib> = {}

    for (const group of layout.groups) {
        for (const item of group.items) {
            const sides: Record<string, SideCalib> = {}

            for (const side of item.sides) {
                const axes: Record<string, AxisParams> = {}
                // A derived axis runs on its source's calibration and has none (as in the backend).
                for (const axis of item.axes) if (!axis.derived) axes[axis.id] = defaultAxisParams(axis.domain)

                sides[side.id] = { mode: 'simple', axes }
            }

            items[item.id] = { lrSync: 0, maxDivergence: { ...DEFAULT_MAX_DIVERGENCE }, sides }
        }
    }

    return { version: 1, global: DEFAULT_GLOBAL, eye: normalizeEye(DEFAULT_EYE), items }
}

/**
 * Find an item in the layout.
 *
 * @param layout The layout.
 * @param id Item id.
 */
export function findItem(layout: Layout | null, id: string): Item | undefined {
    for (const group of layout?.groups ?? []) {
        const found = group.items.find(item => item.id === id)
        if (found) return found
    }

    return undefined
}

/**
 * Stable text for an action: `recenter` or `autoCalibrate:<method>`.
 *
 * @param action An action of the layout.
 */
export function actionKey(action: Action): string {
    return action.kind === 'autoCalibrate' ? `autoCalibrate:${action.method}` : action.kind
}

/**
 * The job an automatic method starts. Each method has a job of the same name.
 *
 * @param method The method of an automatic action.
 */
export function jobKindOf(method: AutoMethod): JobKind {
    return method
}

/**
 * The set of `${item}:${actionKey}` entries the engine cannot run.
 *
 * @param list The `unavailableActions` of the layout info.
 */
export function unavailableSet(list: UnavailableAction[]): Set<string> {
    return new Set(list.map(entry => `${entry.item}:${actionKey(entry.kind)}`))
}

/**
 * The calibration of one axis of one side.
 *
 * @param calibration The calibration.
 * @param item Item id.
 * @param side Side id.
 * @param axis Axis id.
 */
export function axisParamsOf(calibration: Calibration | null, item: string, side: string, axis: string): AxisParams | undefined {
    return calibration?.items[item]?.sides[side]?.axes[axis]
}

/**
 * The filter an axis really runs: its own, or the global default when it inherits.
 *
 * @param params The axis calibration.
 * @param global The engine-wide settings.
 */
export function effectiveFilter(params: AxisParams, global: Global): FilterSettings {
    return params.filter.mode === 'inherit' ? global.filterDefaults : params.filter
}

/**
 * Text of a number with a real minus sign (U+2212), so negatives line up with the plus-less positives.
 *
 * @param value The number.
 * @param decimals Digits after the decimal point.
 */
export function formatSigned(value: number, decimals = 2): string {
    return value.toFixed(decimals).replace('-', '−')
}

/**
 * A configured range as text, for example "−0.62 – 0.58" with an en dash.
 *
 * @param range Lower and upper value.
 */
export function formatRange([lo, hi]: [number, number]): string {
    return `${formatSigned(lo)} – ${formatSigned(hi)}`
}

/**
 * Apply an edit locally, without the normalization of the backend, so the UI can react before the answer arrives.
 * Resets of a whole side or item need the defaults of the layout and are left to the backend: the input is returned
 * unchanged. `resetAxis` is applied when the layout is given (it knows the domain); `resetCenter` needs nothing.
 *
 * @param calibration The calibration to start from; not modified.
 * @param edit The edit to apply.
 * @param layout The layout, for the resets that need a domain.
 * @returns A new calibration, or the same object when the edit cannot be previewed.
 */
export function applyEdit(calibration: Calibration, edit: CalibrationEdit, layout: Layout | null = null): Calibration {
    switch (edit.kind) {
        case 'global':
            return { ...calibration, global: edit.global }

        case 'lrSync': {
            const item = calibration.items[edit.item]
            if (!item) return calibration

            return { ...calibration, items: { ...calibration.items, [edit.item]: { ...item, lrSync: edit.value } } }
        }

        case 'maxDivergence': {
            // Refused for items without L/R sync, as the backend does; the preview then keeps the old value
            const item = calibration.items[edit.item]
            if (!item || !hasMaxDivergence(findItem(layout, edit.item))) return calibration

            const maxDivergence = normalizeMaxDivergence(edit.maxDivergence)

            return { ...calibration, items: { ...calibration.items, [edit.item]: { ...item, maxDivergence } } }
        }

        case 'eye':
            return { ...calibration, eye: normalizeEye(edit.eye) }

        case 'mode': {
            const item = calibration.items[edit.item]
            const side = item?.sides[edit.side]
            if (!item || !side) return calibration

            const sides = { ...item.sides, [edit.side]: { ...side, mode: edit.mode } }

            return { ...calibration, items: { ...calibration.items, [edit.item]: { ...item, sides } } }
        }

        case 'axis': {
            const item = calibration.items[edit.item]
            const side = item?.sides[edit.side]
            if (!item || !side) return calibration

            const axes = { ...side.axes, [edit.axis]: edit.params }
            const sides = { ...item.sides, [edit.side]: { ...side, axes } }

            return { ...calibration, items: { ...calibration.items, [edit.item]: { ...item, sides } } }
        }

        case 'resetAxis': {
            const domain = findItem(layout, edit.item)?.axes.find(a => a.id === edit.axis)?.domain
            if (!domain) return calibration

            return applyEdit(
                calibration,
                { kind: 'axis', item: edit.item, side: edit.side, axis: edit.axis, params: defaultAxisParams(domain) },
                layout
            )
        }

        case 'resetCenter': {
            const item = calibration.items[edit.item]
            if (!item) return calibration

            // A center only matters on centerable axes; the others already hold 0, so zeroing every axis is the same.
            const sides = Object.fromEntries(
                Object.entries(item.sides).map(([id, side]) => [
                    id,
                    {
                        ...side,
                        axes: Object.fromEntries(
                            Object.entries(side.axes).map(([axis, params]) => [axis, { ...params, center: 0 }])
                        )
                    }
                ])
            )

            return { ...calibration, items: { ...calibration.items, [edit.item]: { ...item, sides } } }
        }

        default:
            return calibration
    }
}
