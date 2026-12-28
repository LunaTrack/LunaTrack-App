import type { Attachment } from 'svelte/attachments'
import { openUrl } from '@tauri-apps/plugin-opener'
import { m } from './paraglide/messages'
import { toasts } from './state/toast.svelte'

/** Open an address in the user's browser. The app may only open those that its capability lists. */
export async function openLink(url: string): Promise<void> {
    try {
        await openUrl(url)
    } catch {
        // The address is what the user can still go on with
        toasts.error(m.link_failed({ url }))
    }
}

/** Open the links inside an element in the user's browser. Otherwise the page would take the place of the app. */
export const externalLinks: Attachment = element => {
    const follow = (event: Event) => {
        const link = event.target instanceof Element ? event.target.closest('a') : null
        if (!link) return

        event.preventDefault()

        // The middle button counts too, the right one opens a menu
        if (event instanceof MouseEvent && event.button < 2) void openLink(link.href)
    }

    element.addEventListener('click', follow)
    element.addEventListener('auxclick', follow)

    return () => {
        element.removeEventListener('click', follow)
        element.removeEventListener('auxclick', follow)
    }
}
