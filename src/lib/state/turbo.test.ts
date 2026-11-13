import { afterEach, describe, expect, it, vi } from 'vitest'
import {
    acknowledgeTurbo,
    customFpsRange,
    customFpsSeed,
    FPS_CUSTOM,
    fpsSegment,
    lastCustomFps,
    rememberCustomFps,
    turboAcknowledged
} from './turbo'

/** A storage held in a map, or one that throws on every access. */
function storageStub(broken = false): Storage {
    const items = new Map<string, string>()
    const fail = () => {
        if (broken) throw new Error('blocked')
    }

    return {
        getItem: key => (fail(), items.get(key) ?? null),
        setItem: (key, value) => (fail(), void items.set(key, value)),
        removeItem: key => void items.delete(key),
        clear: () => items.clear(),
        key: () => null,
        length: 0
    }
}

afterEach(() => vi.unstubAllGlobals())

describe('fpsSegment', () => {
    it('puts 0 on Standard, the presets on themselves and every other target on Custom', () => {
        expect(fpsSegment(0)).toBe('0')
        expect(fpsSegment(30)).toBe('30')
        expect(fpsSegment(45)).toBe('45')
        expect(fpsSegment(60)).toBe('60')
        expect(fpsSegment(50)).toBe(FPS_CUSTOM)
        expect(fpsSegment(120)).toBe(FPS_CUSTOM)
    })
})

describe('customFpsRange', () => {
    it('stops at 60 while locked, whatever the camera could reach', () => {
        expect(customFpsRange(false, 12000)).toEqual({ min: 30, max: 60 })
    })

    it('reaches what the camera reaches once unlocked, rounded down and at most 200', () => {
        expect(customFpsRange(true, 8599)).toEqual({ min: 30, max: 85 })
        expect(customFpsRange(true, 25000)).toEqual({ min: 30, max: 200 })
    })

    it('keeps room above 60 when unlocked, while the maximum is unknown or low', () => {
        expect(customFpsRange(true, 0)).toEqual({ min: 30, max: 61 })
        expect(customFpsRange(true, 5500)).toEqual({ min: 30, max: 61 })
    })
})

describe('customFpsSeed', () => {
    const range = { min: 30, max: 60 }

    it('prefers the remembered value, then the current target, then 50', () => {
        expect(customFpsSeed(42, 55, range)).toBe(42)
        expect(customFpsSeed(null, 55, range)).toBe(55)
        expect(customFpsSeed(null, 0, range)).toBe(50)
    })

    it('stays inside the range, which may have shrunk since the value was remembered', () => {
        expect(customFpsSeed(150, 0, range)).toBe(60)
    })
})

describe('remembered choices', () => {
    it('remembers that the warning was read, and a custom target per camera', () => {
        vi.stubGlobal('localStorage', storageStub())

        expect(turboAcknowledged()).toBe(false)
        acknowledgeTurbo()
        expect(turboAcknowledged()).toBe(true)

        expect(lastCustomFps(0)).toBeNull()
        rememberCustomFps(0, 75)
        expect(lastCustomFps(0)).toBe(75)
        expect(lastCustomFps(1)).toBeNull()
    })

    it('ignores a stored target that is no frame rate this device takes', () => {
        const storage = storageStub()
        vi.stubGlobal('localStorage', storage)

        storage.setItem('lunatrack.customFps.2', 'abc')
        expect(lastCustomFps(2)).toBeNull()

        storage.setItem('lunatrack.customFps.2', '500')
        expect(lastCustomFps(2)).toBeNull()
    })

    it('works without storage, asking again and remembering nothing', () => {
        vi.stubGlobal('localStorage', storageStub(true))

        expect(() => acknowledgeTurbo()).not.toThrow()
        expect(turboAcknowledged()).toBe(false)

        expect(() => rememberCustomFps(0, 75)).not.toThrow()
        expect(lastCustomFps(0)).toBeNull()
    })
})
