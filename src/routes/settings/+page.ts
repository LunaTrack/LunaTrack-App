import { redirect } from '@sveltejs/kit'
import { DEFAULT_SECTION } from '$lib/components/settings/sections'
import { place } from '$lib/state/place.svelte'

// Settings has no overview of its own, only sections; it opens the one shown last
export const load = () => {
    redirect(307, `/settings/${place.section ?? DEFAULT_SECTION}`)
}
