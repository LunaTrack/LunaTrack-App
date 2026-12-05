/**
 * Where the avatar is looked at from. Pointer movements are given as they happen on screen, over the mirrored picture:
 * x to the right and y down, in pixels.
 */

export interface OrbitView {
    /** Angle of the camera around the face, in radians; 0 is straight ahead. */
    yaw: number
    /** Height angle of the camera, in radians; positive is from above. */
    pitch: number
    /** Distance as a multiple of the distance that frames the face. */
    zoom: number
    /** How far the middle of the view has moved off the face, in metres. */
    offset: [number, number, number]
}

const TURN_PER_PIXEL = 0.008
const PITCH_LIMIT = 1.2
const ZOOM_PER_WHEEL = 0.001
const ZOOM_RANGE: [number, number] = [0.35, 4]

const clamp = (value: number, low: number, high: number) => Math.min(Math.max(value, low), high)

/** The face seen from straight ahead. */
export function restView(): OrbitView {
    return { yaw: 0, pitch: 0, zoom: 1, offset: [0, 0, 0] }
}

/** The unit vector from the middle of the view to the camera. */
export function viewDirection({ yaw, pitch }: OrbitView): [number, number, number] {
    return [Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), Math.cos(yaw) * Math.cos(pitch)]
}

/** Drag the near side of the head along with the pointer. */
export function turnView(view: OrbitView, dx: number, dy: number): void {
    view.yaw += dx * TURN_PER_PIXEL
    view.pitch = clamp(view.pitch + dy * TURN_PER_PIXEL, -PITCH_LIMIT, PITCH_LIMIT)
}

/**
 * Drag the whole picture along with the pointer.
 *
 * @param metresPerPixel Size of one screen pixel at the middle of the view.
 */
export function shiftView(view: OrbitView, dx: number, dy: number, metresPerPixel: number): void {
    const { yaw, pitch, offset } = view

    // The camera's own right and up. In the mirrored picture a camera moving to its right moves the model right too.
    const right = [Math.cos(yaw), 0, -Math.sin(yaw)]
    const up = [-Math.sin(yaw) * Math.sin(pitch), Math.cos(pitch), -Math.cos(yaw) * Math.sin(pitch)]

    for (const axis of [0, 1, 2]) offset[axis] += (right[axis] * dx + up[axis] * dy) * metresPerPixel
}

/** Zoom by a wheel movement; rolling towards the user moves away. */
export function zoomView(view: OrbitView, wheelDelta: number): void {
    view.zoom = clamp(view.zoom * Math.exp(wheelDelta * ZOOM_PER_WHEEL), ...ZOOM_RANGE)
}
