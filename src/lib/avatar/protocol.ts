/** The messages between a view of the avatar and the worker that draws it. */

import type { AvatarPose } from './mapping'

/** From the page to the worker. The first one is `load`, and the others wait for its `ready` answer. */
export type ToWorker =
    | { type: 'load'; canvas: OffscreenCanvas; model: ArrayBuffer }
    | { type: 'resize'; width: number; height: number; pixelRatio: number }
    | { type: 'draw'; pose: AvatarPose }
    | { type: 'turn' | 'shift'; dx: number; dy: number }
    | { type: 'zoom'; wheelDelta: number }
    | { type: 'resetView' }

/** From the worker to the page. */
export type FromWorker = { type: 'ready' } | { type: 'failed'; reason: string }
