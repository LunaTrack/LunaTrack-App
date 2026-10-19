import { redirect } from '@sveltejs/kit'

// The app opens on Devices
export const load = () => {
    redirect(307, '/devices')
}
