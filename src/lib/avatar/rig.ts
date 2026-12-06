/** The parts of driving the avatar that need no 3D library. */

import type { EyeAngles } from './mapping'

/**
 * Degrees an eye bone turns per degree the wearer's eye turns. The bones sit behind large drawn irises, which a real
 * angle would push out of sight: at the default gaze full scale a value of 1 turns them 12 degrees, the most the model
 * itself asks for.
 */
export const EYE_BONE_RATIO = 0.4

const RADIANS = Math.PI / 180

/**
 * The rotation of an eye bone, in radians and to be applied in YXZ order. The bone is in the model's own frame, where a
 * VRM 0.x face looks along -Z with its right towards +X.
 */
export function eyeBoneRotation({ yaw, pitch }: EyeAngles): { x: number; y: number } {
    return { x: pitch * EYE_BONE_RATIO * RADIANS, y: -yaw * EYE_BONE_RATIO * RADIANS }
}

/** A mesh with shape keys, as the 3D library holds one. */
export interface MorphMesh {
    morphTargetDictionary?: Record<string, number>
    morphTargetInfluences?: number[]
}

/** The weights of every shape key by lower-case name. A model split into several meshes has one of each per mesh. */
export type ShapeSlots = Map<string, { weights: number[]; index: number }[]>

/** Collect the shape keys of the meshes. */
export function shapeSlots(meshes: Iterable<MorphMesh>): ShapeSlots {
    const slots: ShapeSlots = new Map()

    for (const { morphTargetDictionary, morphTargetInfluences } of meshes) {
        if (!morphTargetDictionary || !morphTargetInfluences) continue

        for (const [name, index] of Object.entries(morphTargetDictionary)) {
            const key = name.toLowerCase()
            const list = slots.get(key) ?? []

            list.push({ weights: morphTargetInfluences, index })
            slots.set(key, list)
        }
    }

    return slots
}

/** Set the listed shapes. A shape the model lacks is skipped. */
export function applyShapes(slots: ShapeSlots, shapes: ReadonlyMap<string, number>): void {
    for (const [name, weight] of shapes) {
        for (const slot of slots.get(name) ?? []) slot.weights[slot.index] = weight
    }
}
