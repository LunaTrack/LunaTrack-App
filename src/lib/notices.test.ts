import { describe, expect, it } from 'vitest'
import { INCLUDED_FILES } from './notices'

const texts = import.meta.glob<string>(['../../static/licenses/*.txt', '../../static/fonts/*.txt'], {
    query: '?raw',
    import: 'default',
    eager: true
})

// What the build fetched along with the DLLs; nothing before the first one
const fetched = import.meta.glob<string>('../../src-tauri/runtime/licenses/*-LICENSE.txt', {
    query: '?raw',
    import: 'default',
    eager: true
})

const textOf = (address: string) => texts[`../../static${address}`]

describe('the included files', () => {
    it('have a licence, an address and a text', () => {
        for (const { name, license, url, text } of INCLUDED_FILES) {
            expect(license, name).not.toBe('')
            expect(url, name).toMatch(/^https:\/\//)
            expect(textOf(text)?.length, name).toBeGreaterThan(0)
        }
    })

    // The app has copies of these texts, which an update of a DLL could leave behind
    it('have the licences that came with the DLLs', () => {
        const words = (text: string) =>
            text
                .replace(/^\uFEFF/, '')
                .split(/\s+/)
                .filter(Boolean)

        for (const [path, text] of Object.entries(fetched)) {
            const name = path.split('/').at(-1)!.replace('-LICENSE.txt', '').toLowerCase()

            expect(words(textOf(`/licenses/${name}.txt`) ?? ''), name).toEqual(words(text))
        }
    })
})
