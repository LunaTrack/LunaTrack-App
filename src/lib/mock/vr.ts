import type { VrStatus, VrTest } from '../api/types'

type Args = Record<string, unknown>

/** How long the fake SteamVR takes to start. */
const START_MS = 1500

/**
 * SteamVR handlers. Connecting always works, with a typical eye distance.
 *
 * @param installed Whether to pretend SteamVR is on this PC.
 */
export function createVrHandlers(installed: boolean): Record<string, (args: Args) => unknown> {
    const status: VrStatus = {
        runtime: installed ? 'installed' : 'missing',
        hmdPresent: installed,
        connected: false,
        ipdMm: null,
        test: 'off',
        preview: false,
        error: null,
        autoConnect: true
    }

    return {
        get_vr_status: () => ({ ...status }),
        connect_vr: async () => {
            await new Promise(resolve => setTimeout(resolve, START_MS))

            if (status.runtime === 'installed')
                Object.assign(status, { connected: true, ipdMm: 63.5, error: null, autoConnect: true })

            return { ...status }
        },
        disconnect_vr: () => {
            Object.assign(status, { connected: false, ipdMm: null, test: 'off', preview: false, autoConnect: false })

            return { ...status }
        },
        set_vr_test: args => {
            if (status.connected) Object.assign(status, { test: args.test as VrTest, preview: false })

            return { ...status }
        },
        set_vr_preview: args => {
            if (status.connected) Object.assign(status, { preview: args.on as boolean, test: 'off' })

            return { ...status }
        },
        // The fake jobs store no check, so there is never one to show.
        show_vr_check: () => {
            throw 'no check to show'
        }
    }
}
