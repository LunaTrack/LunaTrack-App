// @ts-expect-error type error without @types/node package
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PALETTES, paletteOf } from './palettes'

// Read as a file: Vitest gives a stylesheet as empty text
const css: string = readFileSync('src/palettes.css', 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')

/** Every token of a palette, from the rules that apply to it, in their order. */
function tokensOf(id: string): Map<string, string> {
    const tokens = new Map<string, string>()

    for (const [, selectors, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
        const applies = selectors
            .split(',')
            .map(selector => selector.trim())
            .some(selector => selector === '[data-palette]' || selector === `[data-palette='${id}']`)
        if (!applies) continue

        for (const [, name, value] of body.matchAll(/(--[\w-]+):\s*([^;]+);/g)) tokens.set(name, value.trim())
    }

    return tokens
}

/** The red, green and blue of a colour, in linear light. */
function linear(hex: string): number[] {
    return [1, 3, 5]
        .map(at => parseInt(hex.slice(at, at + 2), 16) / 255)
        .map(value => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4))
}

/** The relative luminance of a colour, as WCAG defines it. */
function luminance(hex: string): number {
    const [r, g, b] = linear(hex)

    return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

/** The WCAG contrast ratio of two tokens of a palette, following one that stands for another. */
function contrast(tokens: Map<string, string>, a: string, b: string): number {
    const [light, dark] = [a, b]
        .map(name => {
            const value = tokens.get(name) ?? ''

            return tokens.get(/^var\((.+)\)$/.exec(value)?.[1] ?? '') ?? value
        })
        .map(luminance)
        .sort((x, y) => y - x)

    return (light + 0.05) / (dark + 0.05)
}

/** How different two colours look: their distance in oklab. */
function distance(a: string, b: string): number {
    const [from, to] = [a, b].map(hex => {
        const [red, green, blue] = linear(hex)
        const l = Math.cbrt(0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue)
        const m = Math.cbrt(0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue)
        const s = Math.cbrt(0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue)

        return [
            0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s
        ]
    })

    return Math.hypot(...from.map((value, at) => value - to[at]))
}

/** The least contrast each pair needs; the faint text is held to what LunaTrack's own palette has. */
const MINIMUM: [string, string, number][] = [
    ['--ink', '--dusk', 7],
    ['--ink-dim', '--dusk', 4.5],
    ['--ink-faint', '--dusk', 2.9],
    ['--star-ink', '--star', 4.5],
    ['--moon', '--dusk', 3.5],
    ['--ok', '--dusk', 3.5],
    ['--warn', '--dusk', 3.5],
    ['--bad', '--dusk', 3.5],
    ['--info', '--dusk', 3.5],
    ['--calib', '--void', 4.5],
    ['--raw', '--void', 3],
    ['--star-deep', '--void', 3]
]

/** The status colours that must not be taken for one another, and how far apart they are at least. */
const STATUS_PAIRS: [string, string, number][] = [
    // Green and teal need more: at 0.1 people could not tell them apart in Rosé Pine Dawn.
    ['--ok', '--info', 0.102],
    ['--ok', '--warn', 0.09],
    ['--ok', '--bad', 0.09],
    ['--warn', '--bad', 0.09],
    ['--warn', '--info', 0.09],
    ['--bad', '--info', 0.09]
]

describe('palettes.css', () => {
    const expected = [...tokensOf('lunatrack').keys()].sort()

    it.each(PALETTES)('$name defines every colour token', ({ id }) => {
        // A token a palette leaves out would silently show LunaTrack's colour in it.
        expect(css).toContain(`[data-palette='${id}'] {`)
        expect([...tokensOf(id).keys()].sort()).toEqual(expected)
    })

    it.each(PALETTES)('$name keeps its text and marks readable', ({ id }) => {
        const tokens = tokensOf(id)

        for (const [front, back, least] of MINIMUM) {
            expect(contrast(tokens, front, back), `${front} on ${back}`).toBeGreaterThanOrEqual(least)
        }
    })

    it.each(PALETTES)('$name keeps its status colours apart', ({ id }) => {
        const tokens = tokensOf(id)

        for (const [a, b, least] of STATUS_PAIRS) {
            expect(distance(tokens.get(a) ?? '', tokens.get(b) ?? ''), `${a} and ${b}`).toBeGreaterThanOrEqual(least)
        }
    })

    it('has no palette that Settings does not offer', () => {
        const ids = new Set([...css.matchAll(/\[data-palette='([\w-]+)'\]/g)].map(match => match[1]))

        expect([...ids].sort()).toEqual(PALETTES.map(palette => palette.id).sort())
    })
})

describe('PALETTES', () => {
    it('draws over camera pictures with a dark palette only', () => {
        // The landmarks and the crop lines are bright, for a dark picture.
        for (const palette of PALETTES) expect(paletteOf(palette.picture).light).toBe(false)
    })
})

describe('paletteOf', () => {
    it('falls back to the default for an unknown id', () => {
        // An id from a newer version must not leave the page without colours.
        expect(paletteOf('gruvbox-dark').id).toBe('gruvbox-dark')
        expect(paletteOf('neon').id).toBe('lunatrack')
    })
})
