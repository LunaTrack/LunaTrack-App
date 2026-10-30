import { redirect } from '@sveltejs/kit'
import { DEFAULT_SECTION, isSection } from '$lib/components/settings/sections'
import type { PageLoad } from './$types'

// A mistyped or removed section opens the first one instead of an empty page
export const load: PageLoad = ({ params }) => {
    // Filtering became part of Calibration; old links keep working
    if (params.section === 'filtering') redirect(307, '/settings/calibration')

    if (!isSection(params.section)) redirect(307, `/settings/${DEFAULT_SECTION}`)

    return { section: params.section }
}
