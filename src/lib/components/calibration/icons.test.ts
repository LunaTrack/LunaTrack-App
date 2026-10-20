import { describe, expect, it } from 'vitest'
import { itemIcon } from './icons'

describe('itemIcon', () => {
    it('knows the layout icons and falls back for anything else', () => {
        // A hand-edited layout can name any icon; the tile must still draw something.
        const fallback = itemIcon(undefined)

        expect(itemIcon('eye')).not.toBe(fallback)
        expect(itemIcon('smile')).not.toBe(itemIcon('eye'))
        expect(itemIcon('no-such-icon')).toBe(fallback)
        expect(itemIcon('toString')).toBe(fallback)
    })
})
