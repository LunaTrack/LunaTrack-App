import type { VrStatus, VrTest } from '../api/types'

type Args = Record<string, unknown>

/**
 * SteamVR handlers. `?mock=novr` pretends SteamVR isn't installed; otherwise it is, and connecting always works, with a
 * typical eye distance.
 */
export function createVrHandlers(): Record<string, (args: Args) => unknown> {
    const installed = new URLSearchParams(location.search).get('mock') !== 'novr'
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
        connect_vr: () => {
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
