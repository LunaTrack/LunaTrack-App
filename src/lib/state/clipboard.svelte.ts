import type { Domain, Point } from '../api/types'

/** What can be copied between calibration controls. */
export type ClipEntry =
    { kind: 'range'; domain: Domain; value: [number, number] } | { kind: 'curve'; domain: Domain; points: Point[] }

/**
 * The app's own clipboard for calibration values.
 *
 * It lives in memory rather than the system clipboard: values are typed, so a curve never lands in a range,
 * and reading the system clipboard would need a permission prompt in the webview.
 */
class CalibrationClipboard {
    entry = $state.raw<ClipEntry | null>(null)

    /** Keep a copy of a value; the next copy replaces it. */
    copy(entry: ClipEntry): void {
        // Arrays are copied, so later edits of the source cannot change what was copied.
        this.entry =
            entry.kind === 'range'
                ? { ...entry, value: [entry.value[0], entry.value[1]] }
                : { ...entry, points: entry.points.map(p => ({ ...p })) }
    }

    /**
     * The copied value if it fits a control, else null.
     *
     * @param kind What the control edits.
     * @param domain The control's axis domain; values only move between axes of the same domain, whose numbers
     *   mean the same thing.
     */
    pasteable<K extends ClipEntry['kind']>(kind: K, domain: Domain): Extract<ClipEntry, { kind: K }> | null {
        const entry = this.entry

        return entry?.kind === kind && entry.domain === domain ? (entry as Extract<ClipEntry, { kind: K }>) : null
    }
}

export const clipboard = new CalibrationClipboard()
