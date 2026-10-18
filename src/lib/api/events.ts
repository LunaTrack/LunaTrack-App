import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { ClientEvent } from './types'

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
