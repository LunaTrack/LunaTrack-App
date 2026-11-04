/** A typed number: a decimal comma counts as a point. Anything that is not a plain number gives null. */
export function parseNumber(text: string): number | null {
    const trimmed = text.trim().replace(',', '.')
    if (trimmed === '') return null

    const parsed = Number(trimmed)

    return Number.isFinite(parsed) ? parsed : null
}

/** Rounds to the shown precision, which keeps repeated steps free of float drift (0.1 + 0.2), then clamps to min..max. */
export function clampTo(value: number, min: number, max: number, decimals: number): number {
    const rounded = Number(value.toFixed(decimals))

    return Math.min(max, Math.max(min, rounded))
}

/** Where a typed value lands: parsed, rounded to the nearest step from `min`, then clamped. Null when it cannot be parsed. */
export function snapTyped(
    text: string,
    range: { min: number; max: number; step: number; decimals: number },
    parse: (text: string) => number | null = parseNumber
): number | null {
    const parsed = parse(text)
    if (parsed === null || !Number.isFinite(parsed)) return null

    const { min, max, step, decimals } = range

    // Steps count from min, as the slider's own do
    const stepped = step > 0 ? min + Math.round((parsed - min) / step) * step : parsed

    return clampTo(stepped, min, max, decimals)
}

/** The number a text starts with; what follows, such as a unit or an "x", is ignored. */
function leadingNumber(text: string): number | null {
    const match = /^\s*([-+]?\d+(?:[.,]\d+)?)/.exec(text)

    return match ? parseNumber(match[1]) : null
}

/**
 * A parser for a value shown through `format`, when the text is a plain number times a fixed factor (a gain of 24 shown
 * as "1.5x"). Null when the text says anything else, which a caller then shows as the raw number instead.
 *
 * @param format How the value is shown.
 * @param min Lowest value.
 * @param max Highest value.
 * @param step Spacing of the values; the shown text may be rounded by less than half of it.
 */
export function scaledParser(
    format: (value: number) => string,
    min: number,
    max: number,
    step: number
): ((text: string) => number | null) | null {
    // The factor is read off the far end, where a rounded display deviates least in proportion
    const reference = leadingNumber(format(max))
    if (reference === null || reference === 0 || max === 0) return null

    const factor = max / reference

    // Every sampled value must come back from its own text
    for (const value of [min, min + (max - min) / 4, (min + max) / 2, max]) {
        const back = leadingNumber(format(value))

        if (back === null || Math.abs(back * factor - value) > step / 2) return null
    }

    return text => {
        const typed = leadingNumber(text)

        return typed === null ? null : typed * factor
    }
}
