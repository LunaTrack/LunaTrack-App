import { getBuildInfo, getNetworkInfo, toError } from '../api/commands'
import type { BuildInfo, NetworkInfo } from '../api/types'

/** Build info (including a startup failure) and network info. */
class AppStore {
    buildInfo = $state.raw<BuildInfo | null>(null)
    networkInfo = $state.raw<NetworkInfo | null>(null)

    /** Set when the Rust client failed to start; every other command rejects with it. */
    get startupError(): string | null {
        return this.buildInfo?.startupError ?? null
    }

    /**
     * Load the build info. This is the one command that works without a client.
     *
     * @returns An error message if the call itself failed.
     */
    async loadBuildInfo(): Promise<string | null> {
        try {
            this.buildInfo = await getBuildInfo()

            return null
        } catch (error) {
            return toError(error).message
        }
    }

    /** Load the bound addresses; returns an error message on failure. */
    async loadNetworkInfo(): Promise<string | null> {
        try {
            this.networkInfo = await getNetworkInfo()

            return null
        } catch (error) {
            return toError(error).message
        }
    }
}

/** The shared app state. */
export const app = new AppStore()
