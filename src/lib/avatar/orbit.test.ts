import { describe, expect, it } from 'vitest'
import { restView, shiftView, turnView, viewDirection, zoomView } from './orbit'

describe('orbit view', () => {
    it('turns the camera so that the near side follows the pointer in the mirror', () => {
        const view = restView()
        turnView(view, 50, 25)

        const [x, y] = viewDirection(view)
        // A camera gone to its right shows the nose to its left, which the mirror turns to the right
        expect(x).toBeGreaterThan(0)
        // A camera gone up shows the nose lower
        expect(y).toBeGreaterThan(0)
    })

    it('stops short of looking straight down', () => {
        const view = restView()
        turnView(view, 0, 10000)

        expect(view.pitch).toBeLessThan(Math.PI / 2)
    })

    it('shifts the picture with the pointer', () => {
        const view = restView()
        shiftView(view, 10, 20, 0.001)

        expect(view.offset[0]).toBeCloseTo(0.01)
        expect(view.offset[1]).toBeCloseTo(0.02)
        expect(view.offset[2]).toBeCloseTo(0)
    })

    it('zooms within limits', () => {
        const view = restView()
        zoomView(view, 100)
        expect(view.zoom).toBeGreaterThan(1)

        zoomView(view, -1e6)
        expect(view.zoom).toBeGreaterThan(0)
    })
})
