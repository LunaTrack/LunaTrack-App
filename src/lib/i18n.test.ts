import { describe, expect, it } from 'vitest'
import en from '../../messages/en.json'
import ko from '../../messages/ko.json'

const keys = (messages: Record<string, unknown>) => Object.keys(messages).filter(key => key !== '$schema')

describe('message catalogs', () => {
    it('only translates keys that exist in the base catalog', () => {
        // A key present only in ko.json is dead text that no `m.*` call can reach.
        const base = new Set(keys(en))
        const orphans = keys(ko).filter(key => !base.has(key))

        expect(orphans).toEqual([])
    })
})
