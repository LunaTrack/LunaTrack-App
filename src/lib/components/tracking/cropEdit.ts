import { FRAME_SIDE } from '$lib/api/frames'
import type { CameraCrop } from '$lib/api/types'
import { ROI_SIDE } from '$lib/state/config'
import { CROP_SIDE_RANGE } from '$lib/state/settings'

/** What the stage shows: the whole sensor area, or a view zoomed on the crop window. */
export type StageMode = 'whole' | 'window'

/** A rectangle in sensor-area units. */
export interface StageRect {
    x: number
    y: number
    w: number
    h: number
}

/** Degrees per step when the turn handle snaps, so a crop can be set square or at 45 degrees with a little effort. */
const SNAP_DEG = 15

/**
 * Wrap an angle into (-180, 180], the range the backend keeps.
 *
 * @param deg The angle in degrees, any value.
 * @returns The same direction in (-180, 180].
 */
export function normalizeAngle(deg: number): number {
    const wrapped = ((deg % 360) + 360) % 360

    return wrapped > 180 ? wrapped - 360 : wrapped
}

/** Keep a value inside a range. */
function within(value: number, min: number, max: number): number {
    return Math.min(max, Math.max(min, value))
}

/** One decimal place: the settings file keeps numbers this tidy. */
function tenth(value: number): number {
    return Math.round(value * 10) / 10
}

/**
 * The axes of a turned rectangle, as the frame sees them: e1 along its width, e2 along its height.
 *
 * @param angleDeg The clockwise turn in degrees.
 */
function axesOf(angleDeg: number): { e1: [number, number]; e2: [number, number] } {
    const radians = (angleDeg * Math.PI) / 180

    return {
        e1: [Math.cos(radians), Math.sin(radians)],
        e2: [-Math.sin(radians), Math.cos(radians)]
    }
}

/**
 * Bring a crop into the ranges the backend keeps, and round it, so a crop the editor makes is the one that is stored.
 *
 * @param crop The crop, in frame pixels.
 * @returns The clamped crop.
 */
export function clampCrop(crop: CameraCrop): CameraCrop {
    // The angle wraps again after rounding, since -179.96 rounds to -180, which the backend would wrap to 180.
    return {
        centerX: tenth(within(crop.centerX, 0, FRAME_SIDE)),
        centerY: tenth(within(crop.centerY, 0, FRAME_SIDE)),
        width: tenth(within(crop.width, CROP_SIDE_RANGE.min, CROP_SIDE_RANGE.max)),
        height: tenth(within(crop.height, CROP_SIDE_RANGE.min, CROP_SIDE_RANGE.max)),
        angleDeg: normalizeAngle(tenth(normalizeAngle(crop.angleDeg)))
    }
}

/**
 * The four corners of a crop in the frame, in the order top-left, top-right, bottom-right, bottom-left of its own axes.
 *
 * @param crop The crop, in frame pixels.
 * @returns Corner positions in frame pixels.
 */
export function cropCorners(crop: CameraCrop): [number, number][] {
    const { e1, e2 } = axesOf(crop.angleDeg)
    const halfW = crop.width / 2
    const halfH = crop.height / 2

    return [
        [-halfW, -halfH],
        [halfW, -halfH],
        [halfW, halfH],
        [-halfW, halfH]
    ].map(([s, t]) => [crop.centerX + s * e1[0] + t * e2[0], crop.centerY + s * e1[1] + t * e2[1]])
}

/**
 * Move a crop by a distance in the frame. The size and turn stay as they are.
 *
 * @param start The crop when the move began.
 * @param dx Distance along x, in frame pixels.
 * @param dy Distance along y, in frame pixels.
 */
export function movedCrop(start: CameraCrop, dx: number, dy: number): CameraCrop {
    return clampCrop({ ...start, centerX: start.centerX + dx, centerY: start.centerY + dy })
}

/**
 * Drag one edge or corner of a crop. The edge or corner opposite stays where it was, and the sides follow the point.
 *
 * @param start The crop when the drag began.
 * @param sx Which side of the width is dragged: 1 for the right edge, -1 for the left, 0 for neither.
 * @param sy Which side of the height is dragged: 1 for the bottom edge, -1 for the top, 0 for neither.
 * @param point The pointer, in frame pixels.
 */
export function resizedCrop(start: CameraCrop, sx: -1 | 0 | 1, sy: -1 | 0 | 1, point: { x: number; y: number }): CameraCrop {
    const { e1, e2 } = axesOf(start.angleDeg)

    // The fixed corner or edge: the far side from the one dragged, in the crop's own axes.
    const anchor = [
        start.centerX - ((sx * start.width) / 2) * e1[0] - ((sy * start.height) / 2) * e2[0],
        start.centerY - ((sx * start.width) / 2) * e1[1] - ((sy * start.height) / 2) * e2[1]
    ]
    const dx = point.x - anchor[0]
    const dy = point.y - anchor[1]

    // Where the pointer is along the crop's own axes, measured from the anchor.
    const u = dx * e1[0] + dy * e1[1]
    const v = dx * e2[0] + dy * e2[1]

    const width = sx !== 0 ? within(sx * u, CROP_SIDE_RANGE.min, CROP_SIDE_RANGE.max) : start.width
    const height = sy !== 0 ? within(sy * v, CROP_SIDE_RANGE.min, CROP_SIDE_RANGE.max) : start.height

    return clampCrop({
        ...start,
        centerX: anchor[0] + ((sx * width) / 2) * e1[0] + ((sy * height) / 2) * e2[0],
        centerY: anchor[1] + ((sx * width) / 2) * e1[1] + ((sy * height) / 2) * e2[1],
        width,
        height
    })
}

/**
 * Turn a crop so its turn handle points at the pointer. The handle sits above the top edge, so the turn is measured
 * from straight up.
 *
 * @param start The crop when the turn began.
 * @param point The pointer, in frame pixels.
 * @param snap Whether to round the turn to 15 degrees steps, as Shift does.
 */
export function turnedCrop(start: CameraCrop, point: { x: number; y: number }, snap: boolean): CameraCrop {
    let angleDeg = (Math.atan2(point.y - start.centerY, point.x - start.centerX) * 180) / Math.PI + 90

    if (snap) angleDeg = Math.round(angleDeg / SNAP_DEG) * SNAP_DEG

    return clampCrop({ ...start, angleDeg })
}

/**
 * A client position over an element that shows the whole frame, in frame pixels.
 *
 * @param clientX Pointer x, in viewport pixels.
 * @param clientY Pointer y, in viewport pixels.
 * @param rect The element's box in the viewport.
 */
export function toFramePoint(clientX: number, clientY: number, rect: DOMRect): { x: number; y: number } {
    return {
        x: ((clientX - rect.left) / rect.width) * FRAME_SIDE,
        y: ((clientY - rect.top) / rect.height) * FRAME_SIDE
    }
}

/** The Window view's height in area units: the window with a little room round it. The stage keeps 4:3. */
const WINDOW_VIEW_H = ROI_SIDE + 32

/**
 * Whether the Window view shows less than the whole area. In Wide the window already fills most of the area, so it
 * would not.
 *
 * @param area The sensor area of the current scale.
 */
export function hasWindowView(area: { width: number; height: number }): boolean {
    return (WINDOW_VIEW_H * 4) / 3 < area.width
}

/**
 * The part of the sensor area the stage shows, in area units. Whole shows all of it. Window zooms on the crop window
 * with a little room round it, and falls back to the whole area when that room would not be smaller than the area.
 *
 * @param mode Which view is picked.
 * @param area The sensor area of the current scale.
 * @param box The crop window's top-left corner, in area units.
 */
export function stageView(mode: StageMode, area: { width: number; height: number }, box: { x: number; y: number }): StageRect {
    const whole = { x: 0, y: 0, w: area.width, h: area.height }

    if (mode === 'whole' || !hasWindowView(area)) return whole

    const h = WINDOW_VIEW_H
    const w = (h * 4) / 3

    return {
        x: box.x + ROI_SIDE / 2 - w / 2,
        y: box.y + ROI_SIDE / 2 - h / 2,
        w,
        h
    }
}

/**
 * Where the crop window sits on the stage, as percentages of the stage's width and height, so CSS can place it.
 *
 * @param view The part of the area the stage shows.
 * @param box The crop window's top-left corner, in area units.
 */
export function windowStyle(
    view: StageRect,
    box: { x: number; y: number }
): { left: number; top: number; width: number; height: number } {
    return {
        left: ((box.x - view.x) / view.w) * 100,
        top: ((box.y - view.y) / view.h) * 100,
        width: (ROI_SIDE / view.w) * 100,
        height: (ROI_SIDE / view.h) * 100
    }
}
