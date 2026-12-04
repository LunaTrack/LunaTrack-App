import { subscribeLandmarks, unsubscribeLandmarks, type LandmarkPoint, type LandmarksChange } from '../api/landmarks'
import { STREAM_COUNT } from './frames.svelte'

/**
 * The newest landmarks per camera, for the previews to draw. Like the frames they live in plain variables, read by the
 * draw loops; the subscription runs only while some view holds it, so the backend sends nothing nobody draws.
 */
class LandmarkStore {
    private readonly latest: (LandmarkPoint[] | null)[] = Array.from({ length: STREAM_COUNT }, () => null)
    private readonly refusal: boolean[] = Array.from({ length: STREAM_COUNT }, () => false)
    private readonly sequence: number[] = Array.from({ length: STREAM_COUNT }, () => 0)
    private holders = 0

    // Subscribing and unsubscribing go in order, so a quick release and hold cannot end unsubscribed.
    private queue: Promise<void> = Promise.resolve()

    /**
     * Take in changes from the backend.
     *
     * @param changes The cameras whose landmarks changed.
     */
    receive(changes: LandmarksChange[]): void {
        for (const { camera, points, refused } of changes) {
            if (camera >= STREAM_COUNT) continue

            this.latest[camera] = points
            this.refusal[camera] = refused
            this.sequence[camera]++
        }
    }

    /**
     * A camera's newest landmarks.
     *
     * @param camera Camera 0 to 2.
     * @returns The points, or null when there are none to show.
     */
    points(camera: number): LandmarkPoint[] | null {
        return this.latest[camera] ?? null
    }

    /**
     * Whether the quality gate dropped the gaze of the frame a camera's newest landmarks came from.
     *
     * @param camera Camera 0 to 2.
     */
    refused(camera: number): boolean {
        return this.refusal[camera] ?? false
    }

    /**
     * Counts up with every change of a camera's landmarks, so a draw loop can tell when to redraw.
     *
     * @param camera Camera 0 to 2.
     */
    version(camera: number): number {
        return this.sequence[camera] ?? 0
    }

    /**
     * Hold the subscription while a view draws landmarks.
     *
     * @returns A function that ends the hold.
     */
    hold(): () => void {
        if (this.holders++ === 0) this.enqueue(() => subscribeLandmarks(changes => this.receive(changes)))

        let held = true

        return () => {
            if (!held) return

            held = false
            if (--this.holders === 0) {
                this.enqueue(unsubscribeLandmarks)

                // What was last shown is not current once nobody keeps it up to date.
                this.receive(this.latest.map((_, camera) => ({ camera, points: null, refused: false })))
            }
        }
    }

    private enqueue(step: () => Promise<void>): void {
        this.queue = this.queue.then(step).catch(error => console.warn('landmark subscription failed', error))
    }
}

/** The landmarks of all cameras. */
export const landmarks = new LandmarkStore()
