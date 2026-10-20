import { redirect } from '@sveltejs/kit'
import type { PageLoad } from './$types'

// Only the shape is checked here; whether the layout knows the item and side is decided once it is loaded
export const load: PageLoad = ({ params }) => {
    if (!/^[\w-]+$/.test(params.item) || !/^[\w-]+$/.test(params.side)) redirect(307, '/calibration')

    return { item: params.item, side: params.side }
}
