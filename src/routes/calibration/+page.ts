import { redirect } from '@sveltejs/kit'
import { openingItemId } from '$lib/components/calibration/first-item'
import { calibration } from '$lib/state/calibration.svelte'
import { place } from '$lib/state/place.svelte'

// Straight to the item once the layout is known, so the page comes up once. The first time, the page itself waits for it.
export const load = () => {
    const item = openingItemId(calibration.layout, place.item)

    if (item !== undefined) redirect(307, `/calibration/${item}`)
}
