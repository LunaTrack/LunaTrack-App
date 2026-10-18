import { Channel, invoke } from '@tauri-apps/api/core'

/** Frame edge length in pixels. */
export const FRAME_SIDE = 224

/** Pixels per frame. */
export const FRAME_PIXELS = FRAME_SIDE * FRAME_SIDE

/** Bytes before the pixels in a frame message. */
export const FRAME_HEADER_BYTES = 12

/** Total size of one frame message. */
export const FRAME_MESSAGE_BYTES = FRAME_HEADER_BYTES + FRAME_PIXELS

/** A decoded frame message. */
export interface FrameMessage {
    /** Camera 0 to 2. */
    stream: number
    epoch: number
    /** u64 on the wire; a bigint so no precision is lost. */
    frameIndex: bigint
    /** Grayscale, row-major, a view into the received buffer (not a copy). */
    pixels: Uint8Array
}

/**
 * Parse one binary frame message: 12-byte header (stream u8, reserved u8, epoch u16 LE, frame_index u64 LE) then the pixels.
 *
 * @param buf The raw message.
 * @throws If the length is not exactly {@link FRAME_MESSAGE_BYTES}.
 */
export function parseFrame(buf: ArrayBuffer): FrameMessage {
    if (buf.byteLength !== FRAME_MESSAGE_BYTES) {
        throw new Error(`frame message is ${buf.byteLength} bytes, expected ${FRAME_MESSAGE_BYTES}`)
    }

    // Header fields are not aligned to their size, so read them through a DataView.
    const view = new DataView(buf)
    const stream = view.getUint8(0)
    const epoch = view.getUint16(2, true)
    const frameIndex = view.getBigUint64(4, true)

    return { stream, epoch, frameIndex, pixels: new Uint8Array(buf, FRAME_HEADER_BYTES, FRAME_PIXELS) }
}

/**
 * Subscribe to frames. A new subscription replaces the previous one on the Rust side; stop with {@link unsubscribeFrames}.
 * Malformed messages are dropped.
 *
 * @param onFrame Called for each valid frame.
 */
export async function subscribeFrames(onFrame: (frame: FrameMessage) => void): Promise<void> {
    const channel = new Channel<ArrayBuffer>()
    channel.onmessage = buf => {
        try {
            onFrame(parseFrame(buf))
        } catch (error) {
            console.warn('dropped malformed frame', error)
        }
    }

    await invoke('subscribe_frames', { channel })
}

/** Stop frame delivery; the backend drops the channel and discards frames until the next {@link subscribeFrames}. */
export async function unsubscribeFrames(): Promise<void> {
    await invoke('unsubscribe_frames')
}
