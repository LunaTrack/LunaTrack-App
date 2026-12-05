import { Channel, invoke } from '@tauri-apps/api/core'

/** A point on 0..1 of the crop the model read, x to the right and y down. */
export type LandmarkPoint = [number, number]

/** A camera's landmarks changed (`LandmarksView`): new points, or null once there are none to show. */
export interface LandmarksChange {
    /** Camera 0 to 2. */
    camera: number
    /** LEAP's seven points: 0 to 5 round the eye, 6 the pupil. */
    points: LandmarkPoint[] | null
    /** The quality gate dropped the gaze of the frame the points came from. */
    refused: boolean
}

/**
 * Subscribe to landmark changes, sent at most 30 times a second. A new subscription replaces the previous one on the
 * Rust side; stop with {@link unsubscribeLandmarks}.
 *
 * @param onChanges Called with the cameras whose landmarks changed.
 */
export async function subscribeLandmarks(onChanges: (changes: LandmarksChange[]) => void): Promise<void> {
    const channel = new Channel<LandmarksChange[]>()
    channel.onmessage = onChanges

    await invoke('subscribe_landmarks', { channel })
}

/** Stop landmark delivery. */
export async function unsubscribeLandmarks(): Promise<void> {
    await invoke('unsubscribe_landmarks')
}
