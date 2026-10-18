import { describe, expect, it } from 'vitest'
import type { LogLine } from '../api/types'
import { appendLog, LOG_CAPACITY } from './log'

const line = (n: number): LogLine => ({ tsUnixMs: n, level: 'info', message: `m${n}` })

describe('appendLog', () => {
    // Property: lines below capacity are kept in arrival order.
    it('appends in order', () => {
        const lines = appendLog(appendLog([], line(1)), line(2))

        expect(lines.map(l => l.tsUnixMs)).toEqual([1, 2])
    })

    // Property: past capacity the oldest lines are dropped and the length stays at capacity.
    it('drops the oldest lines beyond capacity', () => {
        let lines: LogLine[] = []
        for (let i = 0; i < 5; i++) lines = appendLog(lines, line(i), 3)

        expect(lines.map(l => l.tsUnixMs)).toEqual([2, 3, 4])
    })

    // Property: the default capacity is 500 lines.
    it('keeps the last 500 lines by default', () => {
        let lines: LogLine[] = []
        for (let i = 0; i < LOG_CAPACITY + 10; i++) lines = appendLog(lines, line(i))

        expect(lines).toHaveLength(500)
        expect(lines[0].tsUnixMs).toBe(10)
        expect(lines[499].tsUnixMs).toBe(509)
    })

    // Property: the input array is never mutated.
    it('does not mutate its input', () => {
        const input = [line(1)]
        appendLog(input, line(2))

        expect(input).toHaveLength(1)
    })
})
