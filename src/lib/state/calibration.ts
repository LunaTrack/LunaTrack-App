import type {
    Action,
    AxisParams,
    Calibration,
    CalibrationEdit,
    Domain,
    FilterSettings,
    Global,
    Item,
    ItemCalib,
    Layout,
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
        clamp: [lo, hi]
    }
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
                for (const axis of item.axes) axes[axis.id] = defaultAxisParams(axis.domain)

                sides[side.id] = { mode: 'simple', axes }
            }

            items[item.id] = { lrSync: 0, sides }
        }
    }

    return { version: 1, global: DEFAULT_GLOBAL, items }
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
 * Apply an edit locally, without the normalization of the backend, so the UI can react before the answer arrives.
 * Resets need the defaults of the layout and are left to the backend: the input is returned unchanged.
 *
 * @param calibration The calibration to start from; not modified.
 * @param edit The edit to apply.
 * @returns A new calibration, or the same object when the edit cannot be previewed.
 */
export function applyEdit(calibration: Calibration, edit: CalibrationEdit): Calibration {
    switch (edit.kind) {
        case 'global':
            return { ...calibration, global: edit.global }

        case 'lrSync': {
            const item = calibration.items[edit.item]
            if (!item) return calibration

            return { ...calibration, items: { ...calibration.items, [edit.item]: { ...item, lrSync: edit.value } } }
        }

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

        default:
            return calibration
    }
}
