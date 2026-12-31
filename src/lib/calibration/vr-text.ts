import type { VrGuideText, VrText } from '$lib/api/types'
import { m } from '$lib/paraglide/messages'
import { guideCards } from './guide'
import { wrapText } from './wrap'

/*
 * Text for the headset. The backend draws the overlays but has neither the messages nor the fonts, so each line is
 * drawn here and sent as a mask of its opacity (`src-tauri/src/vr_text.rs`), which the backend colors.
 */

/** Pixels per degree: about as fine as today's headsets show. */
const PX_PER_DEG = 28

/** The widest a line may be, in degrees. Much wider and reading takes turning the head. */
const MAX_LINE_DEG = 38

/** How a kind of line looks: its font as canvas takes it, and its letters' size in degrees. */
interface LineStyle {
    font: string
    sizeDeg: number
    /** Drawn as a filled button with the letters cut out. */
    button?: boolean
}

const FALLBACK = "'Pretendard', sans-serif"

const TITLE: LineStyle = { font: `700 {size}px 'Gmarket Sans', ${FALLBACK}`, sizeDeg: 3 }
const BODY: LineStyle = { font: `500 {size}px ${FALLBACK}`, sizeDeg: 2 }
const PROMPT: LineStyle = { font: `700 {size}px ${FALLBACK}`, sizeDeg: 2.1, button: true }
const RESULT: LineStyle = { font: `600 {size}px ${FALLBACK}`, sizeDeg: 2.2 }

/** A line's height, and the room beside it, as shares of its letters' size. */
const LINE_HEIGHT = 1.4
const LINE_PAD = 0.15
const BUTTON_HEIGHT = 2.1
const BUTTON_PAD = 1

/**
 * Everything a calibration that goes step by step says in the headset, in the app's language.
 *
 * @param kind The calibration.
 */
export async function drawGuide(kind: 'auto' | 'eyelid'): Promise<VrGuideText> {
    const cards = guideCards(kind)
    const prompt = m.calib_guide_trigger()

    await Promise.all([
        ...cards.flatMap(card => [loadFont(TITLE, card.title), loadFont(BODY, card.text)]),
        loadFont(PROMPT, prompt)
    ])

    return {
        cards: cards.map(card => ({ title: drawLine(card.title, TITLE), lines: drawLines(card.text, BODY) })),
        prompt: drawLine(prompt, PROMPT)
    }
}

/**
 * One line of a check's result.
 *
 * @param text The line.
 */
export async function drawResult(text: string): Promise<VrText> {
    await loadFont(RESULT, text)

    return drawLine(text, RESULT)
}

/** The font of a style, with its size filled in. */
function fontOf(style: LineStyle): string {
    return style.font.replace('{size}', String(sizeOf(style)))
}

/** The size of a style's letters in pixels. */
function sizeOf(style: LineStyle): number {
    return Math.round(style.sizeDeg * PX_PER_DEG)
}

/**
 * Load the font a text needs: a canvas doesn't wait for one, it draws in another. Without the font that is still
 * readable, so a failure is no reason to stop.
 */
async function loadFont(style: LineStyle, text: string): Promise<void> {
    try {
        await document.fonts.load(fontOf(style), text)
    } catch {
        // Drawn in the fallback font.
    }
}

/** A canvas context, or an error where there is none. */
function contextOf(canvas: HTMLCanvasElement): CanvasRenderingContext2D {
    const context = canvas.getContext('2d', { willReadFrequently: true })
    if (!context) throw new Error('no canvas to draw text on')

    return context
}

/** Break a text into lines and draw each. */
function drawLines(text: string, style: LineStyle): VrText[] {
    const context = contextOf(document.createElement('canvas'))
    context.font = fontOf(style)

    const lines = wrapText(text, MAX_LINE_DEG * PX_PER_DEG, line => context.measureText(line).width)

    return lines.map(line => drawLine(line, style))
}

/** Draw one line and take its opacity. */
function drawLine(text: string, style: LineStyle): VrText {
    const canvas = document.createElement('canvas')
    const context = contextOf(canvas)
    const size = sizeOf(style)
    const pad = size * (style.button ? BUTTON_PAD : LINE_PAD)

    context.font = fontOf(style)
    canvas.width = Math.max(1, Math.ceil(context.measureText(text).width + 2 * pad))
    canvas.height = Math.ceil(size * (style.button ? BUTTON_HEIGHT : LINE_HEIGHT))

    // Resizing a canvas resets its context
    context.font = fontOf(style)
    context.textAlign = 'center'

    if (style.button) {
        context.beginPath()
        context.roundRect(0, 0, canvas.width, canvas.height, size * 0.5)
        context.fill()
        context.globalCompositeOperation = 'destination-out'
    }

    // Centered by the font's own height, so lines of any letters sit alike
    const metrics = context.measureText(text)
    const baseline = (canvas.height + metrics.fontBoundingBoxAscent - metrics.fontBoundingBoxDescent) / 2
    context.fillText(text, canvas.width / 2, baseline)

    const { data } = context.getImageData(0, 0, canvas.width, canvas.height)
    const mask = new Uint8Array(canvas.width * canvas.height)
    for (let i = 0; i < mask.length; i++) mask[i] = data[i * 4 + 3]

    return { width: canvas.width, height: canvas.height, widthDeg: canvas.width / PX_PER_DEG, mask: toBase64(mask) }
}

/** Bytes as base64. */
function toBase64(bytes: Uint8Array): string {
    let binary = ''

    // In parts, since one call can't take this many arguments
    for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000))

    return btoa(binary)
}
