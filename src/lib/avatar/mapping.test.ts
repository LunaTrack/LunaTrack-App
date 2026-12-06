import { describe, expect, it } from 'vitest'
import { approachPose, avatarPose, restPose } from './mapping'

/** The pose of values given by name, at 30 degrees of gaze full scale. */
const poseOf = (values: Record<string, number | null>) => avatarPose(Object.keys(values), Object.values(values), 30)

describe('avatarPose', () => {
    // Property: a face value drives the shape of the same name, whatever its case, and stays a weight.
    it('maps face values to shapes by name', () => {
        const { shapes } = poseOf({ jawOpen: 0.5, cheekPuffLeft: 1.5, tongueUp: -0.2 })

        expect(Object.fromEntries(shapes)).toEqual({ jawopen: 0.5, cheekpuffleft: 1, tongueup: 0 })
    })

    // Property: openness is the opposite of a blink, and squint goes to its shape.
    it('turns openness into blink', () => {
        const { shapes } = poseOf({ LeftEyeLid: 0.75, RightEyeLid: 1, RightEyeSquint: 0.3 })

        expect(Object.fromEntries(shapes)).toEqual({ eyeblinkleft: 0.25, eyeblinkright: 0, eyesquintright: 0.3 })
    })

    // Property: the widen goes to the eye-wide shape of its side, and the lid stays a blink.
    it('shows the eye widen', () => {
        const { shapes } = poseOf({ LeftEyeLid: 1, LeftEyeWiden: 0.6, RightEyeWiden: 1.4 })

        expect(Object.fromEntries(shapes)).toEqual({ eyeblinkleft: 0, eyewideleft: 0.6, eyewideright: 1 })
    })

    // Property: the brow shows both of its directions around rest, per side.
    it('shows a raised and a lowered brow', () => {
        const { shapes } = poseOf({ LeftEyeBrow: 0.8, RightEyeBrow: -0.4 })

        expect(shapes.get('browouterupleft')).toBeCloseTo(0.8)
        expect(shapes.get('browdownleft')).toBe(0)
        expect(shapes.get('browouterupright')).toBe(0)
        expect(shapes.get('browdownright')).toBeCloseTo(0.4)
        expect(shapes.get('browinnerup')).toBeCloseTo(0.4)
    })

    // Property: each eye turns by its own gaze in degrees, and gaze drives no shape.
    it('turns each eye by its own gaze', () => {
        const pose = poseOf({ LeftEyeX: 0.5, LeftEyeY: -1, RightEyeX: -0.1, RightEyeY: 0 })

        expect(pose.left).toEqual({ yaw: 15, pitch: -30 })
        expect(pose.right.yaw).toBeCloseTo(-3)
        expect(pose.shapes.size).toBe(0)
    })

    // Property: an axis without data is at rest; in particular a missing lid does not close the eye.
    it('rests where there is no value', () => {
        expect(poseOf({ LeftEyeLid: null, LeftEyeBrow: null, LeftEyeX: null, jawOpen: null })).toEqual(restPose())
        expect(avatarPose(['jawOpen'], [], 30)).toEqual(restPose())
    })
})

describe('approachPose', () => {
    // Property: the pose closes in on the target without passing it, and a dropped shape returns to rest.
    it('eases towards the target and back to rest', () => {
        const current = restPose()
        const target = poseOf({ jawOpen: 1, LeftEyeX: 1 })

        approachPose(current, target, 1 / 60)
        expect(current.shapes.get('jawopen')).toBeGreaterThan(0)
        expect(current.shapes.get('jawopen')).toBeLessThan(1)

        approachPose(current, target, 1)
        expect(current.shapes.get('jawopen')).toBeCloseTo(1)
        expect(current.left.yaw).toBeCloseTo(30)

        approachPose(current, restPose(), 1)
        expect(current.shapes.get('jawopen')).toBeCloseTo(0)
        expect(current.left.yaw).toBeCloseTo(0)
    })
})
