import { m } from '$lib/paraglide/messages'
import type { Product } from '$lib/state/releases'

interface ReleaseText {
    title: () => string
    /** Both versions, and what the user does to update. */
    text: (versions: { current: string; latest: string }) => string
}

/** What the user reads about a newer release of each product. */
export const RELEASE_TEXTS: Record<Product, ReleaseText> = {
    app: { title: () => m.app_update_title(), text: versions => m.app_update_text(versions) },
    firmware: { title: () => m.firmware_release_title(), text: versions => m.firmware_release_text(versions) },
    leap: { title: () => m.leap_release_title(), text: versions => m.leap_release_text(versions) }
}
