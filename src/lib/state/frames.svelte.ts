import type { FrameMessage } from '../api/frames'
import { RateMeter } from './rate'

/** Number of camera streams. */
export const STREAM_COUNT = 3

// Pixel buffers live in plain variables, not reactive state: drawing is imperative and must not trigger Svelte updates per frame.
const latest: (FrameMessage | null)[] = Array.from({ length: STREAM_COUNT }, () => null)
const fresh: boolean[] = Array.from({ length: STREAM_COUNT }, () => false)
const meters: RateMeter[] = Array.from({ length: STREAM_COUNT }, () => new RateMeter(performance.now()))

/** Per-stream UI frame rate, refreshed about once a second. */
class FrameRates {
    fps = $state.raw<number[]>(Array.from({ length: STREAM_COUNT }, () => 0))
}

/** UI frame rate per stream (frames received by the page, not the backend decode rate). */
export const frameRates = new FrameRates()

/**
 * Store the newest frame of a stream; an unread older frame is replaced.
 *
 * @param frame A parsed frame.
 */
export function pushFrame(frame: FrameMessage): void {
    if (frame.stream >= STREAM_COUNT) return

    latest[frame.stream] = frame
    fresh[frame.stream] = true
    meters[frame.stream].tick()
}

/**
 * Take the newest frame of a stream if it arrived since the last call.
 *
 * @param stream Camera 0 to 2.
 * @returns The frame, or null if there is nothing new.
 */
export function takeFrame(stream: number): FrameMessage | null {
    if (!fresh[stream]) return null

    fresh[stream] = false

    return latest[stream]
}

/**
 * Start publishing the per-stream frame rate once a second.
 *
 * @returns A function that stops the timer.
 */
export function startRateTimer(): () => void {
    const timer = setInterval(() => {
        const now = performance.now()
        frameRates.fps = meters.map(m => m.sample(now))
    }, 1000)

    return () => clearInterval(timer)
}
