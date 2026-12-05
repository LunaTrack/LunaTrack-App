import type { CameraCrop } from './api/types'
import { FULL_CROP } from './state/settings'

/**
 * Expand grayscale pixels into RGBA in place (alpha 255), so one `ImageData` can be reused for every frame.
 *
 * @param gray Grayscale source, one byte per pixel.
 * @param rgba Destination, four bytes per pixel; must hold at least `gray.length * 4` bytes.
 * @throws If the destination is too small.
 */
export function grayToRgba(gray: Uint8Array, rgba: Uint8ClampedArray): void {
    if (rgba.length < gray.length * 4) {
        throw new Error(`destination holds ${rgba.length} bytes, need ${gray.length * 4}`)
    }

    for (let i = 0, o = 0; i < gray.length; i++, o += 4) {
        const v = gray[i]
        rgba[o] = v
        rgba[o + 1] = v
        rgba[o + 2] = v
        rgba[o + 3] = 255
    }
}

/**
 * Whether a crop is the whole frame, which the painter copies as it is.
 *
 * @param crop The crop.
 */
export function isFullCrop(crop: CameraCrop): boolean {
    return (
        crop.centerX === FULL_CROP.centerX &&
        crop.centerY === FULL_CROP.centerY &&
        crop.width === FULL_CROP.width &&
        crop.height === FULL_CROP.height &&
        crop.angleDeg === FULL_CROP.angleDeg
    )
}

/**
 * The mean brightness of a frame, rounded to the nearest value. Mirrors `frame_mean` in the backend.
 *
 * @param pixels Grayscale pixels of the frame.
 * @returns The mean, or 0 for no pixels.
 */
export function frameMean(pixels: Uint8Array): number {
    if (pixels.length === 0) return 0

    let sum = 0
    for (const value of pixels) sum += value

    return Math.round(sum / pixels.length)
}

/** Draws frames into one canvas through a crop, reusing its buffers for every frame. */
export class FramePainter {
    private readonly image: ImageData
    private readonly buffer: HTMLCanvasElement
    private readonly bufferCtx: CanvasRenderingContext2D

    /**
     * @param ctx The canvas to draw on.
     * @param side Its side and the frame's, in pixels.
     */
    constructor(
        private readonly ctx: CanvasRenderingContext2D,
        private readonly side: number
    ) {
        this.image = ctx.createImageData(side, side)

        // putImageData ignores transforms, so a turned frame goes through a second canvas.
        this.buffer = document.createElement('canvas')
        this.buffer.width = side
        this.buffer.height = side
        this.bufferCtx = this.buffer.getContext('2d') as CanvasRenderingContext2D
    }

    /**
     * Draw a frame the way the models read it: the crop's rectangle stretched onto the whole canvas,
     * with the frame's mean brightness outside the frame. Mirrors `apply_crop` in crates/tracking.
     *
     * @param pixels Grayscale pixels of the frame.
     * @param crop The part of the frame to show.
     */
    paint(pixels: Uint8Array, crop: CameraCrop): void {
        grayToRgba(pixels, this.image.data)

        if (isFullCrop(crop)) {
            this.ctx.putImageData(this.image, 0, 0)

            return
        }

        this.bufferCtx.putImageData(this.image, 0, 0)

        const { ctx, side } = this
        const mean = frameMean(pixels)

        ctx.save()
        ctx.fillStyle = `rgb(${mean} ${mean} ${mean})`
        ctx.fillRect(0, 0, side, side)

        // The inverse of apply_crop in crates/tracking/src/preprocess.rs: frame -> crop's own axes -> canvas.
        ctx.translate(side / 2, side / 2)
        ctx.scale(side / crop.width, side / crop.height)
        ctx.rotate((-crop.angleDeg * Math.PI) / 180)
        ctx.translate(-crop.centerX, -crop.centerY)
        ctx.drawImage(this.buffer, 0, 0)
        ctx.restore()
    }
}
