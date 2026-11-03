import Cpu from '@lucide/svelte/icons/cpu'
import Download from '@lucide/svelte/icons/download'
import Palette from '@lucide/svelte/icons/palette'
import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal'
import Wifi from '@lucide/svelte/icons/wifi'
import Wrench from '@lucide/svelte/icons/wrench'
import type { Component } from 'svelte'
import { m } from '$lib/paraglide/messages'

/** One page of Settings. */
export interface Section {
    slug: string
    icon: Component
    /** Localized title; call while rendering, since messages are not reactive. */
    title: () => string
}

export const SECTIONS: readonly Section[] = [
    { slug: 'appearance', icon: Palette, title: () => m.settings_appearance() },
    { slug: 'connection', icon: Wifi, title: () => m.settings_connection() },
    { slug: 'device', icon: Cpu, title: () => m.settings_device() },
    { slug: 'update', icon: Download, title: () => m.settings_update() },
    { slug: 'calibration', icon: SlidersHorizontal, title: () => m.settings_calibration() },
    { slug: 'developer', icon: Wrench, title: () => m.settings_developer() }
]

/** The section a bare `/settings` opens, and the fallback for an unknown one. */
export const DEFAULT_SECTION = SECTIONS[0].slug

/** Whether a URL segment names a section. */
export function isSection(slug: string): boolean {
    return SECTIONS.some(section => section.slug === slug)
}
