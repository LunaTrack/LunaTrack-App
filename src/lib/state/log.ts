import type { LogLine } from '../api/types'

/** Number of log lines kept in the UI. */
export const LOG_CAPACITY = 500

/**
 * Append a line to a bounded log, dropping the oldest lines beyond `capacity`.
 * Pure: returns a new array and leaves `lines` untouched.
 *
 * @param lines The current log, oldest first.
 * @param line The line to append.
 * @param capacity Maximum number of lines kept.
 */
export function appendLog(lines: readonly LogLine[], line: LogLine, capacity: number = LOG_CAPACITY): LogLine[] {
    const next = [...lines, line]

    // Trim from the front so the newest lines survive.
    return next.length > capacity ? next.slice(next.length - capacity) : next
}
