/**
 * Turns the preview values, named like the OSC addresses, into what the avatar shows. Sides are the wearer's own: the
 * mirror view is the renderer's business.
 */

/** Where one eye looks, in degrees from straight ahead. */
export interface EyeAngles {
    /** Positive is to the wearer's right. */
    yaw: number
    /** Positive is up. */
    pitch: number
}

/** What the avatar shows at one moment. */
export interface AvatarPose {
    /** Shape key weights from 0 to 1, by lower-case name. A shape that is not listed is at 0. */
    shapes: Map<string, number>
    left: EyeAngles
    right: EyeAngles
}

/** Time constant of {@link approachPose} in seconds: long enough to hide the 30 Hz steps, too short to be felt. */
const EASE_SEC = 0.04

/** The names of the eye values, which are not shape keys of their own. */
const EYE_NAME = /^(?:Left|Right)Eye(?:X|Y|Lid|Squint|Widen|Brow)$/

/** The face at rest, looking ahead. */
export function restPose(): AvatarPose {
    return { shapes: new Map(), left: { yaw: 0, pitch: 0 }, right: { yaw: 0, pitch: 0 } }
}

const weight = (value: number) => Math.min(Math.max(value, 0), 1)

/**
 * The pose the values ask for. An axis without a value is at rest.
 *
 * @param names The names of the values.
 * @param values The values in the order of the names.
 * @param gazeFullScaleDeg How many degrees a gaze value of 1 stands for.
 */
export function avatarPose(names: readonly string[], values: readonly (number | null)[], gazeFullScaleDeg: number): AvatarPose {
    const pose = restPose()
    const byName = new Map<string, number>()

    names.forEach((name, index) => {
        const value = values[index]
        if (value === null || value === undefined) return

        byName.set(name, value)

        // The face addresses are spelled like the model's shape keys, apart from the case
        if (!EYE_NAME.test(name)) pose.shapes.set(name.toLowerCase(), weight(value))
    })

    let browRaise = 0
    let hasBrow = false

    for (const side of ['Left', 'Right'] as const) {
        const lower = side.toLowerCase() as 'left' | 'right'
        const lid = byName.get(`${side}EyeLid`)
        const squint = byName.get(`${side}EyeSquint`)
        const widen = byName.get(`${side}EyeWiden`)
        const brow = byName.get(`${side}EyeBrow`)

        // The eyes turn by their bones only: the model's eyeLook shapes would move them a second time
        pose[lower].yaw = (byName.get(`${side}EyeX`) ?? 0) * gazeFullScaleDeg
        pose[lower].pitch = (byName.get(`${side}EyeY`) ?? 0) * gazeFullScaleDeg

        if (lid !== undefined) pose.shapes.set(`eyeblink${lower}`, weight(1 - lid))
        if (squint !== undefined) pose.shapes.set(`eyesquint${lower}`, weight(squint))
        if (widen !== undefined) pose.shapes.set(`eyewide${lower}`, weight(widen))

        // The brow is signed around its rest, raised above zero
        if (brow !== undefined) {
            pose.shapes.set(`browouterup${lower}`, weight(brow))
            pose.shapes.set(`browdown${lower}`, weight(-brow))
            browRaise += weight(brow)
            hasBrow = true
        }
    }

    // One shape raises both inner brows
    if (hasBrow) pose.shapes.set('browinnerup', browRaise / 2)

    return pose
}

/**
 * Move a pose towards another, so that a view drawing faster than the values arrive moves smoothly, and an axis that lost
 * its data eases back to rest.
 *
 * @param current The pose to move, changed in place.
 * @param target Where it is heading.
 * @param seconds Time since the last call.
 */
export function approachPose(current: AvatarPose, target: AvatarPose, seconds: number): void {
    const share = 1 - Math.exp(-Math.max(seconds, 0) / EASE_SEC)
    const step = (from: number, to: number) => from + (to - from) * share

    // A shape the target no longer lists heads for 0, and stays listed so the view keeps writing it
    for (const name of new Set([...current.shapes.keys(), ...target.shapes.keys()])) {
        current.shapes.set(name, step(current.shapes.get(name) ?? 0, target.shapes.get(name) ?? 0))
    }

    for (const side of ['left', 'right'] as const) {
        current[side].yaw = step(current[side].yaw, target[side].yaw)
        current[side].pitch = step(current[side].pitch, target[side].pitch)
    }
}
