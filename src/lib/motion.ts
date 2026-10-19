import { settings } from './state/settings.svelte'

/** Whether motion should be skipped: the OS preference or Settings > Appearance. */
export function reducedMotion(): boolean {
    return settings.value.reduceMotion || matchMedia('(prefers-reduced-motion: reduce)').matches
}
