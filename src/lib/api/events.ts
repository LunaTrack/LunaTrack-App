import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { ClientEvent, ProfileView } from './types'

/** Name of the Tauri event carrying {@link ClientEvent}. */
export const CLIENT_EVENT = 'client-event'

/**
 * Listen for client events.
 *
 * @param handler Called for each event.
 * @returns The unlisten function.
 */
export function listenClientEvents(handler: (event: ClientEvent) => void): Promise<UnlistenFn> {
    return listen<ClientEvent>(CLIENT_EVENT, e => handler(e.payload))
}

/** Name of the Tauri event carrying the capture profile's {@link ProfileView}. */
export const PROFILE_EVENT = 'capture-profile'

/**
 * Listen for changes of the capture profile: its push to the device, a save there, or a change of this PC's values.
 *
 * @param handler Called for each change.
 * @returns The unlisten function.
 */
export function listenProfile(handler: (view: ProfileView) => void): Promise<UnlistenFn> {
    return listen<ProfileView>(PROFILE_EVENT, e => handler(e.payload))
}
