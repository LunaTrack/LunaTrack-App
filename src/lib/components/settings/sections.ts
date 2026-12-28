import Info from '@lucide/svelte/icons/info'
import Palette from '@lucide/svelte/icons/palette'
import ScanEye from '@lucide/svelte/icons/scan-eye'
import Settings2 from '@lucide/svelte/icons/settings-2'
import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal'
import Wrench from '@lucide/svelte/icons/wrench'
import type { Component } from 'svelte'
import { m } from '$lib/paraglide/messages'

/** One page of Settings. The app-level ones only: everything about a device lives on the Devices page. */
export interface Section {
    slug: string
    icon: Component
    /** Localized title; call while rendering, since messages are not reactive. */
    title: () => string
}

export const SECTIONS: readonly Section[] = [
    { slug: 'general', icon: Settings2, title: () => m.settings_general() },
    { slug: 'appearance', icon: Palette, title: () => m.settings_appearance() },
    { slug: 'calibration', icon: SlidersHorizontal, title: () => m.settings_calibration() },
    { slug: 'tracking', icon: ScanEye, title: () => m.settings_tracking() },
    { slug: 'developer', icon: Wrench, title: () => m.settings_developer() },
    { slug: 'about', icon: Info, title: () => m.settings_about() }
]

/** The section a bare `/settings` opens, and the fallback for an unknown one. */
export const DEFAULT_SECTION = SECTIONS[0].slug

/** Whether a URL segment names a section. */
export function isSection(slug: string): boolean {
    return SECTIONS.some(section => section.slug === slug)
}
