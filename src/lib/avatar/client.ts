/** The page's side of an avatar drawn by a worker. */

import type { AvatarPose } from './mapping'
import type { FromWorker, ToWorker } from './protocol'

// The model is large, so it is fetched once however often a view opens
const files = new Map<string, Promise<ArrayBuffer>>()

function fetchModel(url: string): Promise<ArrayBuffer> {
    let file = files.get(url)

    if (!file) {
        file = fetch(url).then(response => {
            if (!response.ok) throw new Error(`${url}: ${response.status}`)

            return response.arrayBuffer()
        })
        file.catch(() => files.delete(url))
        files.set(url, file)
    }

    return file
}

/** An avatar drawn into a canvas. Changes show with the worker's next frame. */
export interface RemoteAvatar {
    /** Resolves when the avatar can be drawn; messages sent earlier are lost. */
    ready: Promise<void>
    /** Fit the canvas to a size in CSS pixels. */
    resize(width: number, height: number): void
    /** Show a pose. */
    draw(pose: AvatarPose): void
    /** Turn the view by a pointer movement on screen, in pixels. */
    turn(dx: number, dy: number): void
    /** Move the picture by a pointer movement on screen, in pixels. */
    shift(dx: number, dy: number): void
    /** Zoom by a wheel movement. */
    zoom(wheelDelta: number): void
    /** Look at the face from straight ahead again. */
    resetView(): void
    /** End the worker, which frees the model and the graphics context. */
    close(): void
}

/**
 * Start drawing the avatar.
 *
 * @param canvas Where to draw. It is handed to the worker for good, so a canvas can be opened once.
 * @param url The VRM 0.x model.
 */
export function openAvatar(canvas: HTMLCanvasElement, url: string): RemoteAvatar {
    const worker = new Worker(new URL('./scene.worker.ts', import.meta.url), { type: 'module' })
    const surface = canvas.transferControlToOffscreen()
    const send = (message: ToWorker, transfer: Transferable[] = []) => worker.postMessage(message, transfer)
    let closed = false

    const ready = new Promise<void>((resolve, reject) => {
        worker.onmessage = ({ data }: MessageEvent<FromWorker>) =>
            data.type === 'ready' ? resolve() : reject(new Error(data.reason))
        worker.onerror = event => reject(new Error(event.message || 'the avatar worker did not start'))

        fetchModel(new URL(url, document.baseURI).href).then(file => {
            if (closed) return

            // The worker gets a copy of its own, and the fetched file stays for the next view
            const model = file.slice(0)
            send({ type: 'load', canvas: surface, model }, [surface, model])
        }, reject)
    })

    return {
        ready,
        resize: (width, height) => send({ type: 'resize', width, height, pixelRatio: window.devicePixelRatio }),
        draw: pose => send({ type: 'draw', pose }),
        turn: (dx, dy) => send({ type: 'turn', dx, dy }),
        shift: (dx, dy) => send({ type: 'shift', dx, dy }),
        zoom: wheelDelta => send({ type: 'zoom', wheelDelta }),
        resetView: () => send({ type: 'resetView' }),
        close() {
            closed = true
            worker.terminate()
        }
    }
}
