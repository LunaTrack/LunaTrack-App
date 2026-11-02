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

/** How a camera is shown on this PC. The device and the frames know nothing of it. */
export interface FrameView {
    /** Clockwise, 0 to 359. */
    rotationDeg: number
    /** 100 is one frame pixel per canvas pixel. */
    zoomPercent: number
    /** Fills the canvas where the turned or shrunk frame leaves it empty. */
    padColor: string
}

/**
 * Whether a view shows the frame as it is.
 *
 * @param view The view.
 */
export function isPlainView(view: FrameView): boolean {
    return view.rotationDeg === 0 && view.zoomPercent === 100
}

/** Draws frames into one canvas through a view, reusing its buffers for every frame. */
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
     * Draw a frame.
     *
     * @param pixels Grayscale pixels of the frame.
     * @param view How to show it.
     */
    paint(pixels: Uint8Array, view: FrameView): void {
        grayToRgba(pixels, this.image.data)

        if (isPlainView(view)) {
            this.ctx.putImageData(this.image, 0, 0)

            return
        }

        this.bufferCtx.putImageData(this.image, 0, 0)

        const { ctx, side } = this

        ctx.save()
        ctx.fillStyle = view.padColor
        ctx.fillRect(0, 0, side, side)
        ctx.translate(side / 2, side / 2)
        ctx.rotate((view.rotationDeg * Math.PI) / 180)
        ctx.scale(view.zoomPercent / 100, view.zoomPercent / 100)
        ctx.drawImage(this.buffer, -side / 2, -side / 2)
        ctx.restore()
    }
}
