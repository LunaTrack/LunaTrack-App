/**
 * Break a text into lines that fit a width, at its spaces. A word wider than a line gets a line of its own.
 *
 * The lines come out as even as the fewest lines allow, so a card doesn't end in a single word.
 *
 * @param text The text; runs of spaces count as one.
 * @param maxWidth The widest a line may be, in the unit of `measure`.
 * @param measure Gives a line's width.
 */
export function wrapText(text: string, maxWidth: number, measure: (line: string) => number): string[] {
    const words = text.split(/\s+/).filter(Boolean)
    if (words.length === 0) return []

    const lines = fill(words, maxWidth, measure)

    // The narrowest limit that still needs no more lines spreads the words evenly
    let low = maxWidth / 2
    let high = maxWidth

    for (let i = 0; i < 12; i++) {
        const middle = (low + high) / 2

        if (fill(words, middle, measure).length > lines.length) low = middle
        else high = middle
    }

    return fill(words, high, measure)
}

/** Fill each line with as many words as fit. */
function fill(words: string[], maxWidth: number, measure: (line: string) => number): string[] {
    const lines: string[] = []
    let line = ''

    for (const word of words) {
        const longer = line ? `${line} ${word}` : word

        if (line && measure(longer) > maxWidth) {
            lines.push(line)
            line = word
        } else {
            line = longer
        }
    }

    return [...lines, line]
}
