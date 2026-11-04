import { describe, expect, it } from 'vitest'
import type { Item, Layout } from '$lib/api/types'
import { firstItemId } from './first-item'

const item = (id: string): Item => ({
    id,
    label: id,
    sides: [],
    axes: [],
    lrSync: false,
    gazeView: false,
    actions: [],
    advanced: true
})

describe('firstItemId', () => {
    // Property: the first item in layout order wins, even when an earlier group is empty.
    it('skips empty groups', () => {
        const layout: Layout = {
            version: 1,
            groups: [
                { id: 'a', label: 'a', items: [] },
                { id: 'b', label: 'b', items: [item('gaze'), item('eyelid')] }
            ]
        }

        expect(firstItemId(layout)).toBe('gaze')
    })

    // Property: no items means no target, so the redirect from the bare address cannot loop.
    it('has no answer without items', () => {
        expect(firstItemId(null)).toBeUndefined()
        expect(firstItemId({ version: 1, groups: [] })).toBeUndefined()
        expect(firstItemId({ version: 1, groups: [{ id: 'a', label: 'a', items: [] }] })).toBeUndefined()
    })
})
