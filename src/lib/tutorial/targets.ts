import { untrack } from 'svelte'
import type { Attachment } from 'svelte/attachments'
import { SvelteMap } from 'svelte/reactivity'
import type { TourTarget } from './bubbles'

/** The elements the tutorial can point at, while they are on screen. */
export const tourTargets = new SvelteMap<TourTarget, Element>()

/**
 * Let the tutorial point at an element: `<Button {@attach tourTarget('captureStart')}>`.
 *
 * @param target What it is for the tutorial.
 * @param around Point at the nearest element around it that matches this selector instead, such as the row of a switch.
 */
export function tourTarget(target: TourTarget, around?: string): Attachment {
    return attached => {
        const element = (around === undefined ? null : attached.closest(around)) ?? attached

        // Untracked, or every target that comes would run this one again
        untrack(() => tourTargets.set(target, element))

        return () => {
            // Its successor may be there already, as when one device's page gives way to another's
            if (tourTargets.get(target) === element) tourTargets.delete(target)
        }
    }
}
