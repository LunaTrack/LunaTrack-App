/**
 * Draws one avatar. Reading the model and handing it to the graphics card take long enough to be felt, so all of that,
 * and three.js with it, lives off the page's thread.
 */

import { restPose } from './mapping'
import type { FromWorker, ToWorker } from './protocol'
import { createAvatarScene, type AvatarScene } from './scene'

let scene: AvatarScene | undefined
let pose = restPose()
let scheduled = false

const answer = (message: FromWorker) => self.postMessage(message)

/** Draw once with the next frame, however many changes arrive before it. */
function schedule() {
    if (scheduled) return

    scheduled = true
    requestAnimationFrame(() => {
        scheduled = false
        scene?.draw(pose)
    })
}

self.onmessage = async ({ data }: MessageEvent<ToWorker>) => {
    if (data.type === 'load') {
        try {
            scene = await createAvatarScene(data.canvas, data.model)
            answer({ type: 'ready' })
        } catch (error) {
            answer({ type: 'failed', reason: String(error) })
        }

        return
    }

    if (!scene) return

    switch (data.type) {
        case 'resize':
            scene.resize(data.width, data.height, data.pixelRatio)
            break
        case 'draw':
            pose = data.pose
            break
        case 'turn':
            scene.turn(data.dx, data.dy)
            break
        case 'shift':
            scene.shift(data.dx, data.dy)
            break
        case 'zoom':
            scene.zoom(data.wheelDelta)
            break
        case 'resetView':
            scene.resetView()
            break
    }

    schedule()
}
