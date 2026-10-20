import { redirect } from '@sveltejs/kit'
import type { PageLoad } from './$types'

// Only the shape is checked here; whether the layout knows the item is decided once the layout is loaded
export const load: PageLoad = ({ params }) => {
    if (!/^[\w-]+$/.test(params.item)) redirect(307, '/calibration')

    return { item: params.item }
}
