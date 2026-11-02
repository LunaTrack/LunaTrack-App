import { untrack } from 'svelte'
import type { FrameMessage } from '../api/frames'
import { RateMeter } from './rate'

/** Number of camera streams. */
export const STREAM_COUNT = 3

// Pixel buffers live in plain variables, not reactive state: drawing is imperative and must not trigger Svelte updates per frame.
const latest: (FrameMessage | null)[] = Array.from({ length: STREAM_COUNT }, () => null)
const sequence: number[] = Array.from({ length: STREAM_COUNT }, () => 0)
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
    sequence[frame.stream]++
    meters[frame.stream].tick()
}

/** Whether a popup holds the camera views of the page behind it, which nobody can watch meanwhile. */
class ViewHold {
    private holders = $state(0)

    /** Whether any popup holds the views. */
    get held(): boolean {
        return this.holders > 0
    }

    /**
     * Hold the views. Popups call this from an effect, which must not come to depend on the count it changes.
     *
     * @returns A function that ends the hold.
     */
    hold(): () => void {
        untrack(() => this.holders++)

        return () => untrack(() => this.holders--)
    }
}

/** The hold on the page's camera views. */
export const viewHold = new ViewHold()

/** One viewer's read position in a stream, so several viewers each get every newest frame. */
export class FrameReader {
    // Starts at the present: a frame older than the viewer may be from a capture that has ended.
    private seen: number

    /** @param stream Camera 0 to 2. */
    constructor(private readonly stream: number) {
        this.seen = sequence[stream]
    }

    /**
     * The newest frame if it arrived since the last call.
     *
     * @returns The frame, or null if there is nothing new.
     */
    next(): FrameMessage | null {
        if (this.seen === sequence[this.stream]) return null

        this.seen = sequence[this.stream]

        return latest[this.stream]
    }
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
