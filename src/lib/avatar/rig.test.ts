import { describe, expect, it } from 'vitest'
import { applyShapes, EYE_BONE_RATIO, eyeBoneRotation, shapeSlots } from './rig'

describe('eyeBoneRotation', () => {
    it('turns right and up in the model frame', () => {
        const { x, y } = eyeBoneRotation({ yaw: 30, pitch: 15 })

        expect(x).toBeCloseTo((15 * EYE_BONE_RATIO * Math.PI) / 180)
        expect(y).toBeCloseTo((-30 * EYE_BONE_RATIO * Math.PI) / 180)
    })
})

describe('shape keys', () => {
    it('sets a shape on every mesh that has it, ignoring the case of its name', () => {
        const first = { morphTargetDictionary: { jawOpen: 0, tongueOut: 1 }, morphTargetInfluences: [0, 0] }
        const second = { morphTargetDictionary: { jawOpen: 0 }, morphTargetInfluences: [0] }

        applyShapes(
            shapeSlots([first, second, {}]),
            new Map([
                ['jawopen', 0.5],
                ['tonguetwistleft', 1]
            ])
        )

        expect(first.morphTargetInfluences).toEqual([0.5, 0])
        expect(second.morphTargetInfluences).toEqual([0.5])
    })
})
