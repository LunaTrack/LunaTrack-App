import { tick } from 'svelte'
import { cubicOut } from 'svelte/easing'
import type { TransitionConfig } from 'svelte/transition'
import { settings } from './state/settings.svelte'

/** The times of `app.css` (`--t-quick`, `--t-mid`), in ms, for what Svelte animates itself. */
export const QUICK_MS = 140
export const MID_MS = 240

/** How long a new palette or language takes to fade in, in ms. */
const TURN_MS = 320

/** Whether motion should be skipped: the OS preference or Settings > Appearance. */
export function reducedMotion(): boolean {
    return settings.value.reduceMotion || matchMedia('(prefers-reduced-motion: reduce)').matches
}

/** A duration for Svelte's transitions, which the style sheet's rule for reduced motion does not reach. */
export function motionMs(ms: number): number {
    return reducedMotion() ? 0 : ms
}

/**
 * Svelte transition of a row that comes and goes in a column: it opens and closes in height, so what is below it glides
 * instead of jumping. The column's gap opens with it, which takes a flex column, since a grid keeps the gap of an empty row.
 */
export function reveal(node: Element): TransitionConfig {
    // A new row has this to come in with, and would settle a second time after it (`.arrive`)
    if (node instanceof HTMLElement) node.style.animation = 'none'

    const style = getComputedStyle(node)
    const height = parseFloat(style.height)
    const top = parseFloat(style.paddingTop)
    const bottom = parseFloat(style.paddingBottom)
    const gap = node.parentElement ? parseFloat(getComputedStyle(node.parentElement).rowGap) || 0 : 0

    return {
        duration: motionMs(MID_MS),
        easing: cubicOut,
        css: t => `
            height: ${t * height}px;
            min-height: 0;
            flex-shrink: 0;
            margin-top: ${(t - 1) * gap}px;
            padding-top: ${t * top}px;
            padding-bottom: ${t * bottom}px;
            overflow: clip;
            opacity: ${t};
        `
    }
}

// The newest crossfade; an older one that was cut short does not end its longer time
let current: ViewTransition | null = null

/**
 * Change the look of the whole window in one crossfade, as for another palette.
 *
 * @param change Makes the change; what it does to the state is on the page once this has run.
 */
export function crossfade(change: () => void): void {
    if (!document.startViewTransition || reducedMotion()) {
        change()

        return
    }

    const { style } = document.documentElement

    style.setProperty('--t-turn', `${TURN_MS}ms`)

    const transition = document.startViewTransition(async () => {
        change()
        await tick()
    })

    current = transition

    // Rejects when another one takes over at once
    transition.ready.catch(() => {})
    transition.finished.finally(() => {
        if (current === transition) style.removeProperty('--t-turn')
    })
}

/** Resolves once the parts of a new page (`.arrive`) have come to rest, so that they can be pointed at. */
export async function arrived(): Promise<void> {
    const settling = document
        .getAnimations()
        .filter(animation => animation instanceof CSSAnimation && animation.animationName === 'lt-settle')

    await Promise.allSettled(settling.map(animation => animation.finished))
}
