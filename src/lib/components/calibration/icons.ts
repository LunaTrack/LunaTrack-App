import Eye from '@lucide/svelte/icons/eye'
import EyeClosed from '@lucide/svelte/icons/eye-closed'
import MoveDiagonal from '@lucide/svelte/icons/move-diagonal'
import MoveHorizontal from '@lucide/svelte/icons/move-horizontal'
import MoveVertical from '@lucide/svelte/icons/move-vertical'
import ScanFace from '@lucide/svelte/icons/scan-face'
import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal'
import Smile from '@lucide/svelte/icons/smile'

/** The icons a layout may name; a bundle only carries what it lists here. */
const ICONS: Record<string, typeof Eye> = {
    eye: Eye,
    'eye-closed': EyeClosed,
    'move-diagonal': MoveDiagonal,
    'move-horizontal': MoveHorizontal,
    'move-vertical': MoveVertical,
    'scan-face': ScanFace,
    smile: Smile
}

/**
 * The icon of an item. A missing or unknown name (a user-edited layout may use any) gets a neutral icon.
 *
 * @param name The `icon` of the layout item.
 */
export function itemIcon(name: string | undefined): typeof Eye {
    return (name !== undefined && Object.hasOwn(ICONS, name) ? ICONS[name] : undefined) ?? SlidersHorizontal
}
