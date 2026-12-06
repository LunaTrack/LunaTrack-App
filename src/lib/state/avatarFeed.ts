import { subscribePreview, unsubscribePreview } from '../api/commands'
import type { PreviewFrame } from '../api/types'

/**
 * The newest values for the avatar preview. Like the landmarks they live in plain variables, read by the render loop; the
 * subscription runs only while some view holds it, so the backend sends nothing nobody draws.
 */
class AvatarFeed {
    private valueNames: readonly string[] = []
    private latest: readonly (number | null)[] = []
    private holders = 0

    // Subscribing and unsubscribing go in order, so a quick release and hold cannot end unsubscribed.
    private queue: Promise<void> = Promise.resolve()

    /** The names of {@link values}, empty until the backend has told them. */
    get names(): readonly string[] {
        return this.valueNames
    }

    /** The newest values in the order of {@link names}, empty when there are none. */
    get values(): readonly (number | null)[] {
        return this.latest
    }

    /**
     * Hold the subscription while a view shows the avatar.
     *
     * @returns A function that ends the hold.
     */
    hold(): () => void {
        if (this.holders++ === 0) {
            this.enqueue(async () => {
                this.valueNames = await subscribePreview(frame => this.receive(frame))
            })
        }

        let held = true

        return () => {
            if (!held) return

            held = false
            if (--this.holders === 0) {
                this.enqueue(async () => {
                    await unsubscribePreview()

                    // A view may have taken hold again meanwhile; its subscription is queued behind this step.
                    this.latest = []
                })
            }
        }
    }

    private receive(frame: PreviewFrame): void {
        // A frame still on its way after the last view let go is not current.
        if (this.holders > 0) this.latest = frame.values
    }

    private enqueue(step: () => Promise<void>): void {
        this.queue = this.queue.then(step).catch(error => console.warn('preview subscription failed', error))
    }
}

/** The feed of the avatar preview. */
export const avatarFeed = new AvatarFeed()
