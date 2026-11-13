import { describe, expect, it } from 'vitest'
import type { SessionState } from '../api/types'
import {
    captureOf,
    clampRoi,
    configKey,
    failureAction,
    LatestSender,
    mergeItems,
    offendingKey,
    packRawReg,
    rawRegValue,
    roiArea,
    roiCentre,
    skipRowsY
} from './config'

/** A sender whose requests stay open until the test answers them. */
function heldSender() {
    const sent: string[][] = []
    const answers: (() => void)[] = []
    const sender = new LatestSender<string>(batch => {
        sent.push(batch)

        return new Promise(resolve => answers.push(resolve))
    })

    return { sender, sent, answer: () => answers.shift()?.() }
}

/** Lets the sender's loop run after an answer. */
const tick = () => new Promise(resolve => setTimeout(resolve))

describe('LatestSender', () => {
    it('sends the first and the newest value of a burst and nothing between', async () => {
        const { sender, sent, answer } = heldSender()

        for (const value of ['a', 'b', 'c', 'd']) sender.send(new Map([[1, value]]))

        expect(sent).toEqual([['a']])

        answer()
        await tick()
        expect(sent).toEqual([['a'], ['d']])

        answer()
        await sender.settled()
        expect(sent).toHaveLength(2)
    })

    it('keeps values of other keys that wait during a request', async () => {
        const { sender, sent, answer } = heldSender()

        sender.send(new Map([[1, 'first']]))
        sender.send(new Map([[1, 'flip']]))
        sender.send(new Map([[2, 'gain']]))

        answer()
        await tick()

        expect(sent[1]).toEqual(['flip', 'gain'])

        answer()
        await sender.settled()
    })

    it('says a key is queued only while a newer value waits', async () => {
        const { sender, answer } = heldSender()

        sender.send(new Map([[1, 'a']]))
        expect(sender.isQueued(1)).toBe(false)

        sender.send(new Map([[1, 'b']]))
        expect(sender.isQueued(1)).toBe(true)

        answer()
        await tick()
        expect(sender.isQueued(1)).toBe(false)

        answer()
        await sender.settled()
    })

    it('settles at once for an empty batch', async () => {
        const { sender, sent } = heldSender()

        sender.send(new Map())
        await sender.settled()

        expect(sent).toEqual([])
    })
})

describe('failureAction', () => {
    it('keeps the confirmed values after a refusal, since it changed nothing', () => {
        for (const reason of ['INVALID_PARAM', 'INVALID_STATE', 'DENIED', 'BUSY', 'LOCAL']) {
            expect(failureAction(reason)).toBe('revert')
        }
    })

    it('asks the device after FAILED or TIMEOUT, since entries may have applied', () => {
        expect(failureAction('FAILED')).toBe('reload')
        expect(failureAction('TIMEOUT')).toBe('reload')
    })
})

describe('offendingKey', () => {
    const items = [
        { param: 0x19, target: 0, value: 20 },
        { param: 0x1a, target: 1, value: 5 }
    ]

    it('finds the entry a refusal names', () => {
        expect(offendingKey(items, { reason: 'INVALID_PARAM', detail: 1, text: '' })).toBe(configKey(0x1a, 1))
    })

    it('finds none without a detail or for an index past the end', () => {
        expect(offendingKey(items, { reason: 'BUSY', detail: null, text: '' })).toBeNull()
        expect(offendingKey(items, { reason: 'INVALID_PARAM', detail: 9, text: '' })).toBeNull()
    })
})

describe('mergeItems', () => {
    it('takes reply values over old ones and leaves the input alone', () => {
        const before = new Map([[configKey(0x10, 0), 900]])
        const after = mergeItems(before, [{ param: 0x10, target: 0, value: 500 }])

        expect(after.get(configKey(0x10, 0))).toBe(500)
        expect(before.get(configKey(0x10, 0))).toBe(900)
    })
})

describe('captureOf', () => {
    const session = (state: SessionState) => ({
        state,
        deviceId: null,
        deviceName: null,
        encrypted: false
    })

    it('gives the capture state only while connected', () => {
        expect(captureOf(session({ kind: 'connected', capture: 'fault', epoch: null }))).toBe('fault')
        expect(captureOf(session({ kind: 'recovering', reason: '' }))).toBeNull()
        expect(captureOf(null)).toBeNull()
    })
})

describe('crop window', () => {
    it('has the ranges of the spec', () => {
        expect(roiArea(0)).toEqual({ width: 320, height: 240, maxX: 96, maxY: 16 })
        expect(roiArea(1)).toEqual({ width: 640, height: 480, maxX: 416, maxY: 256 })
    })

    it('centres where the device centres', () => {
        expect(roiCentre(0)).toEqual({ x: 48, y: 8 })
        expect(roiCentre(1)).toEqual({ x: 208, y: 128 })
    })

    it('stays inside its area on whole pixels', () => {
        expect(clampRoi(0, -5, 99)).toEqual({ x: 0, y: 16 })
        expect(clampRoi(1, 1000, 10.6)).toEqual({ x: 416, y: 11 })
    })
})

describe('RAW_REG', () => {
    it('packs page, register and value as the spec lays them out', () => {
        expect(packRawReg({ page: 1, register: 0xd3, value: 0x40 })).toBe(0x1d340)
        expect(rawRegValue(0x1d340)).toBe(0x40)
    })
})

describe('skipRowsY', () => {
    // Property: with rows skipped the sensor takes a window top only up to 12, rounded down to even.
    it('limits the window top to 12 and rounds it down to an even row', () => {
        expect(skipRowsY(0)).toBe(0)
        expect(skipRowsY(7)).toBe(6)
        expect(skipRowsY(12)).toBe(12)
        expect(skipRowsY(16)).toBe(12)
    })
})
