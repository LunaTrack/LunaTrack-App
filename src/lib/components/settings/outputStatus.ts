import type { OutputSettings, OutputStatus } from '$lib/api/types'
import { m } from '$lib/paraglide/messages'

/**
 * The line that says what the output does: why it stopped, what it sends, or that it waits for data.
 *
 * @param output The output settings; the host and port are named while sending.
 * @param status The output status.
 * @returns The line to show.
 */
export function outputStatusText(output: OutputSettings, status: OutputStatus): string {
    if (status.error !== null) return m.track_output_status_error({ error: status.error })

    if (status.sending) {
        return m.track_output_status_sending({ host: output.host, port: output.port, rate: Math.round(status.rateHz) })
    }

    return m.track_output_status_waiting()
}
