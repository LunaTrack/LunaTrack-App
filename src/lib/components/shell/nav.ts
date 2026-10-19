import Radio from '@lucide/svelte/icons/radio'
import ScanFace from '@lucide/svelte/icons/scan-face'
import Settings from '@lucide/svelte/icons/settings'
import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal'
import type { Component } from 'svelte'
import { m } from '$lib/paraglide/messages'

/** One top-level page, shown in the dock and as the title of the window. */
export interface NavItem {
    href: string
    icon: Component
    /** Localized name; call while rendering, since messages are not reactive. */
    label: () => string
}

export const NAV_ITEMS: readonly NavItem[] = [
    { href: '/devices', icon: Radio, label: () => m.nav_devices() },
    { href: '/tracking', icon: ScanFace, label: () => m.nav_tracking() },
    { href: '/calibration', icon: SlidersHorizontal, label: () => m.nav_calibration() },
    { href: '/settings', icon: Settings, label: () => m.nav_settings() }
]

/**
 * Whether a path belongs to a nav item: the item itself or anything below it, so `/settings/appearance` is Settings.
 *
 * @param pathname The current path.
 * @param href The item's path.
 */
export function isActive(pathname: string, href: string): boolean {
    return pathname === href || pathname.startsWith(`${href}/`)
}

/** The nav item a path belongs to, if any. */
export function navItemFor(pathname: string): NavItem | undefined {
    return NAV_ITEMS.find(item => isActive(pathname, item.href))
}
