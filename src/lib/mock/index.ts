// Dev-only: lets `pnpm dev` run in a plain browser by standing in for the Tauri backend.
// It mocks the old firmware: it has no device configuration, firmware update or session administration. Only the
// tracker of `?mock=first` has capture settings.

// The query is read now: SvelteKit redirects `/` to `/devices` and drops it before the layout mounts.
const scenario = import.meta.env.DEV ? new URLSearchParams(location.search).get('mock') : null

/**
 * Install the fake backend when the page runs outside Tauri. Does nothing in the real app, and the
 * whole mock is left out of production builds because `import.meta.env.DEV` is a build-time constant.
 */
export async function installDevMock(): Promise<void> {
    if (!import.meta.env.DEV || '__TAURI_INTERNALS__' in window) return

    const { installBackend } = await import('./backend')
    installBackend(scenario)
}
