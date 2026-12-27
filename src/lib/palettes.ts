/** One colour palette the user can choose; its colours are in src/palettes.css under the same id. */
export interface Palette {
    id: string
    /** The palette's own name, the same in every language. */
    name: string
    light: boolean
    /** The palette for what is drawn over a camera picture, which stays dark whatever surrounds it. */
    picture: string
}

/** The palettes in the order Settings shows them; the first is the fallback. Mirrors `SUPPORTED_PALETTES` in the backend. */
export const PALETTES: readonly Palette[] = [
    { id: 'lunatrack', name: 'LunaTrack', light: false, picture: 'lunatrack' },
    { id: 'catppuccin-mocha', name: 'Catppuccin Mocha', light: false, picture: 'catppuccin-mocha' },
    { id: 'catppuccin-macchiato', name: 'Catppuccin Macchiato', light: false, picture: 'catppuccin-macchiato' },
    { id: 'gruvbox-dark', name: 'Gruvbox Dark', light: false, picture: 'gruvbox-dark' },
    { id: 'catppuccin-latte', name: 'Catppuccin Latte', light: true, picture: 'catppuccin-mocha' },
    { id: 'rose-pine-dawn', name: 'Rosé Pine Dawn', light: true, picture: 'lunatrack' }
]

/**
 * Find a palette by its id.
 *
 * @param id Requested palette.
 * @returns The palette, or the default one for an unknown id.
 */
export function paletteOf(id: string): Palette {
    return PALETTES.find(palette => palette.id === id) ?? PALETTES[0]
}

/**
 * The logo for the app's own surfaces.
 *
 * @param palette The palette in use.
 * @returns The path of the picture; a light palette gets the one that brings its own night, since the moon and the star are pale.
 */
export function logoOf(palette: Palette): string {
    return palette.light ? '/logo/LunaColoredBg.svg' : '/logo/LunaColored.svg'
}
