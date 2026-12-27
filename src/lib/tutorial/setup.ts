import type { DeviceView } from '../api/types'
import { m } from '$lib/paraglide/messages'

/** The step the settings name while the tutorial is still at the setup guide, before the steps of the window. */
export const SETUP_STEP = 'setup'

/** One page of the guide that puts a new tracker on the Wi-Fi. */
export interface SetupPage {
    id: 'power' | 'light' | 'phone' | 'wifi' | 'find'
    /** Localized texts; call while rendering, since messages are not reactive. */
    label: () => string
    title: () => string
}

export const SETUP_PAGES: readonly SetupPage[] = [
    { id: 'power', label: () => m.setup_power(), title: () => m.setup_power_title() },
    { id: 'light', label: () => m.setup_light(), title: () => m.setup_light_title() },
    { id: 'phone', label: () => m.setup_phone(), title: () => m.setup_phone_title() },
    { id: 'wifi', label: () => m.setup_wifi(), title: () => m.setup_wifi_title() },
    { id: 'find', label: () => m.setup_find(), title: () => m.setup_find_title() }
]

/**
 * Find where a page is in the guide.
 *
 * @param id The page.
 */
export function setupPageOf(id: SetupPage['id']): number {
    return SETUP_PAGES.findIndex(page => page.id === id)
}

/**
 * The trackers that are on the network now. One that is only remembered from an earlier pairing does not count.
 *
 * @param devices All devices the app lists.
 */
export function trackersOnNetwork(devices: readonly DeviceView[]): DeviceView[] {
    return devices.filter(device => device.connected || device.discovered)
}
