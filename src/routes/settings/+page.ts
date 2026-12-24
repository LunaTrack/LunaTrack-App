import { redirect } from '@sveltejs/kit'
import { DEFAULT_SECTION } from '$lib/components/settings/sections'

// Settings has no overview of its own, only sections
export const load = () => {
    redirect(307, `/settings/${DEFAULT_SECTION}`)
}
