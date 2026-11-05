import { describe, expect, it } from 'vitest'
import layoutJson from '../../../crates/calib/schema/default_layout.json'
import messages from '../../../messages/en.json'
import type { Layout } from '../api/types'
import {
    actionKey,
    advancedSnapshot,
    applyEdit,
    axisParamsOf,
    defaultAxisParams,
    defaultCalibration,
    effectiveFilter,
    findItem,
    formatRange,
    formatSigned,
    jobKindOf,
    restoreEdits,
    simpleEdits,
    unavailableSet
} from './calibration'

const layout = layoutJson as Layout

describe('defaultCalibration', () => {
    it('covers every item, side and axis of the layout', () => {
        // The backend answers with a complete calibration, so the mock and the tests must too.
        const calibration = defaultCalibration(layout)

        const ids = layout.groups.flatMap(group => group.items.map(item => item.id))

        expect(Object.keys(calibration.items)).toEqual(ids)
        expect(ids).toEqual(expect.arrayContaining(['gaze', 'eyelid', 'jaw_x', 'jaw_z', 'jaw_open', 'mouth_smile', 'tongue_out']))
        expect(Object.keys(calibration.items.gaze.sides)).toEqual(['left', 'right'])
        expect(Object.keys(calibration.items.gaze.sides.left.axes)).toEqual(['x', 'y'])
    })

    it('uses the domain bounds for the identity map', () => {
        // Unit axes start at [0, 1] and signed ones at [-1, 1], as AxisParams::default_for does.
        expect(defaultAxisParams('unit').range).toEqual([0, 1])
        expect(defaultAxisParams('signed').clamp).toEqual([-1, 1])
        expect(defaultAxisParams('signed').curve).toEqual([
            { x: -1, y: -1 },
            { x: 1, y: 1 }
        ])
    })
})

describe('layout labels', () => {
    // A key without a message silently shows as raw text, so every one the layout names has to exist.
    it('all have a message', () => {
        const keys = layout.groups.flatMap(group => [
            group.label,
            ...group.items.flatMap(item => [
                item.label,
                ...item.sides.map(side => side.label),
                ...item.axes.map(axis => axis.label)
            ])
        ])

        expect(keys.filter(key => !Object.hasOwn(messages, key))).toEqual([])
    })
})

describe('findItem', () => {
    it('finds items across groups and returns undefined for unknown ids', () => {
        // Routes address an item by id alone, and a stale route must not crash.
        expect(findItem(layout, 'jaw_open')?.id).toBe('jaw_open')
        expect(findItem(layout, 'nope')).toBeUndefined()
        expect(findItem(null, 'gaze')).toBeUndefined()
    })
})

describe('unavailableSet', () => {
    it('keys entries by item and action, including the auto-calibrate method', () => {
        // The UI asks about one button at a time, so the key must tell two auto methods apart.
        const set = unavailableSet([
            { item: 'gaze', kind: { kind: 'recenter' } },
            { item: 'eyelid', kind: { kind: 'autoCalibrate', method: 'eyelid' } }
        ])

        expect(set.has('gaze:recenter')).toBe(true)
        expect(set.has('eyelid:autoCalibrate:eyelid')).toBe(true)
        expect(set.has('eyelid:autoCalibrate:lookAround')).toBe(false)
        expect(actionKey({ kind: 'autoCalibrate', method: 'lookAround' })).toBe('autoCalibrate:lookAround')
    })
})

describe('jobKindOf', () => {
    // Property: each automatic method starts the job of the same name, so the button needs no table.
    it('gives the job of each automatic method', () => {
        expect(jobKindOf('lookAround')).toBe('lookAround')
        expect(jobKindOf('eyelid')).toBe('eyelid')
        expect(jobKindOf('expression')).toBe('expression')
    })
})

describe('applyEdit', () => {
    const base = defaultCalibration(layout)

    it('replaces one axis without touching the original or the other axes', () => {
        // Svelte state is replaced, not mutated, so the previous value stays valid for a revert.
        const params = { ...defaultAxisParams('signed'), center: 0.2 }
        const next = applyEdit(base, { kind: 'axis', item: 'gaze', side: 'left', axis: 'x', params })

        expect(axisParamsOf(next, 'gaze', 'left', 'x')?.center).toBe(0.2)
        expect(axisParamsOf(next, 'gaze', 'left', 'y')).toBe(base.items.gaze.sides.left.axes.y)
        expect(axisParamsOf(base, 'gaze', 'left', 'x')?.center).toBe(0)
    })

    it('applies mode, lrSync and global edits', () => {
        // These are the edits the UI previews before the backend confirms.
        const mode = applyEdit(base, { kind: 'mode', item: 'gaze', side: 'right', mode: 'graph' })
        const sync = applyEdit(base, { kind: 'lrSync', item: 'gaze', value: 0.7 })
        const global = applyEdit(base, { kind: 'global', global: { ...base.global, engineRateHz: 90 } })

        expect(mode.items.gaze.sides.right.mode).toBe('graph')
        expect(sync.items.gaze.lrSync).toBe(0.7)
        expect(global.global.engineRateHz).toBe(90)
    })

    it('leaves the calibration alone for resets and unknown targets', () => {
        // A reset needs the backend defaults; an unknown id must not create an entry.
        expect(applyEdit(base, { kind: 'resetItem', item: 'gaze' })).toBe(base)
        expect(applyEdit(base, { kind: 'lrSync', item: 'nope', value: 1 })).toBe(base)
    })
})

describe('effectiveFilter', () => {
    it('resolves inherit to the global default and keeps an own filter', () => {
        // Inherit is a pointer to the default, never a filter by itself.
        const { global } = defaultCalibration(layout)
        const inherit = defaultAxisParams('unit')
        const own = { ...inherit, filter: { mode: 'predict' as const, tuning: { kind: 'strength' as const, value: 0.2 } } }

        expect(effectiveFilter(inherit, global)).toBe(global.filterDefaults)
        expect(effectiveFilter(own, global).mode).toBe('predict')
    })
})

describe('applyEdit resets', () => {
    const base = defaultCalibration(layout)
    const moved = applyEdit(base, {
        kind: 'axis',
        item: 'gaze',
        side: 'left',
        axis: 'x',
        params: { ...defaultAxisParams('signed'), center: 0.3, range: [-0.5, 0.5] }
    })

    it('resetCenter zeroes the center of every axis of every side and keeps the rest', () => {
        // Recentering is undone for the whole item at once, without touching range or other items.
        const both = applyEdit(moved, {
            kind: 'axis',
            item: 'gaze',
            side: 'right',
            axis: 'y',
            params: { ...defaultAxisParams('signed'), center: -0.2 }
        })
        const next = applyEdit(both, { kind: 'resetCenter', item: 'gaze' })

        expect(axisParamsOf(next, 'gaze', 'left', 'x')?.center).toBe(0)
        expect(axisParamsOf(next, 'gaze', 'right', 'y')?.center).toBe(0)
        expect(axisParamsOf(next, 'gaze', 'left', 'x')?.range).toEqual([-0.5, 0.5])
        expect(next.items.eyelid).toBe(both.items.eyelid)
    })

    it('resetAxis restores the domain defaults only with the layout', () => {
        // The domain lives in the layout, so without it the backend answer decides.
        const edit = { kind: 'resetAxis', item: 'gaze', side: 'left', axis: 'x' } as const
        const next = applyEdit(moved, edit, layout)

        expect(axisParamsOf(next, 'gaze', 'left', 'x')).toEqual(defaultAxisParams('signed'))
        expect(applyEdit(moved, edit)).toBe(moved)
    })
})

describe('formatRange', () => {
    it('uses a real minus sign and an en dash', () => {
        // The typographic characters keep the numbers aligned and readable next to a label.
        expect(formatSigned(-0.624)).toBe('−0.62')
        expect(formatSigned(0.5, 1)).toBe('0.5')
        expect(formatRange([-0.62, 0.58])).toBe('−0.62 – 0.58')
    })
})

describe('Simple and Advanced', () => {
    const calibrationLayout = layoutJson as unknown as Layout
    const gaze = findItem(calibrationLayout, 'gaze')!

    // An item with everything only Advanced can set: a graph fit, a custom filter and a changed clamp.
    function tuned() {
        const calib = structuredClone(defaultCalibration(calibrationLayout).items.gaze)

        calib.sides.left.mode = 'graph'
        calib.sides.left.axes.x.filter = { mode: 'smooth', tuning: { kind: 'strength', value: 0.8 } }
        calib.sides.left.axes.x.clamp = [-0.5, 0.5]

        return calib
    }

    it('has nothing to undo for an item that only uses what Simple shows', () => {
        // Such an item switches back without asking.
        expect(simpleEdits(gaze, defaultCalibration(calibrationLayout).items.gaze)).toEqual([])
    })

    it('counts a graph fit, a custom filter and a changed clamp as advanced', () => {
        const edits = simpleEdits(gaze, tuned())

        expect(edits.map(edit => edit.kind)).toEqual(['axis', 'mode'])

        const axisEdit = edits[0]
        if (axisEdit.kind !== 'axis') throw new Error('expected an axis edit')

        expect(axisEdit.params.filter.mode).toBe('inherit')
        expect(axisEdit.params.clamp).toEqual([-1, 1])
    })

    it('brings back what Advanced held, and keeps a range edited on Simple', () => {
        const before = tuned()
        const snapshot = advancedSnapshot(gaze, before)

        // A time on Simple: everything advanced undone, and the range changed there.
        const simple = structuredClone(defaultCalibration(calibrationLayout).items.gaze)
        simple.sides.left.axes.x.range = [-0.2, 0.2]

        const edits = restoreEdits(gaze, simple, snapshot)
        const axisEdit = edits.find(edit => edit.kind === 'axis' && edit.side === 'left' && edit.axis === 'x')

        if (axisEdit?.kind !== 'axis') throw new Error('expected an axis edit')

        expect(axisEdit.params.filter).toEqual(before.sides.left.axes.x.filter)
        expect(axisEdit.params.clamp).toEqual([-0.5, 0.5])
        expect(axisEdit.params.range).toEqual([-0.2, 0.2])
        expect(edits).toContainEqual({ kind: 'mode', item: 'gaze', side: 'left', mode: 'graph' })
    })

    it('has nothing to bring back without a snapshot', () => {
        expect(restoreEdits(gaze, tuned(), undefined)).toEqual([])
    })
})
