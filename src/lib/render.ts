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
