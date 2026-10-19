import { redirect } from '@sveltejs/kit'

// Settings has no overview of its own, only sections
export const load = () => {
    redirect(307, '/settings/appearance')
}
