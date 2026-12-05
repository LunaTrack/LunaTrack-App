import { describe, expect, it } from 'vitest'
import type { OutputSettings } from '$lib/api/types'
import { m } from '$lib/paraglide/messages'
import { outputStatusText } from './outputStatus'

const output: OutputSettings = { enabled: true, host: '127.0.0.1', port: 8888, prefix: '' }

describe('outputStatusText', () => {
    // Property: an error is shown before anything else, so a stopped output never reads as sending.
    it('shows the error over the sending state', () => {
        expect(outputStatusText(output, { sending: true, rateHz: 60, error: 'the socket closed' })).toBe(
            m.track_output_status_error({ error: 'the socket closed' })
        )
    })

    // Property: while sending, the line names the target and gives the rate as a whole number.
    it('names the target and rounds the rate', () => {
        expect(outputStatusText(output, { sending: true, rateHz: 59.6, error: null })).toBe(
            m.track_output_status_sending({ host: '127.0.0.1', port: 8888, rate: 60 })
        )
    })

    // Property: with nothing to send yet, the line says it waits for data.
    it('waits for data when nothing is sent', () => {
        expect(outputStatusText(output, { sending: false, rateHz: 0, error: null })).toBe(m.track_output_status_waiting())
    })
})
