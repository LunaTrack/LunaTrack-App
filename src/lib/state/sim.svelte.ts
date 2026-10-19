import { setSimFaults, startEmbeddedSim, stopEmbeddedSim } from '../api/commands'
import { NO_FAULTS, type SimFaults, type SimStarted } from '../api/types'

/** The embedded simulator as this window last left it; it lives here so leaving Settings does not forget it. */
class SimStore {
    /** The key and address of the running simulator, or null when it is stopped. */
    started = $state.raw<SimStarted | null>(null)

    /** The faults last requested. A complete copy, so every control always has a value. */
    faults = $state.raw<Required<SimFaults>>({ ...NO_FAULTS })

    /** Start the simulator; an empty key generates one. */
    async start(key: string | null): Promise<void> {
        this.started = await startEmbeddedSim(key)

        // A new simulator starts without faults.
        this.faults = { ...NO_FAULTS }
    }

    async stop(): Promise<void> {
        await stopEmbeddedSim()

        this.started = null
        this.faults = { ...NO_FAULTS }
    }

    /** Remember the faults and send them to the simulator. */
    async applyFaults(faults: Required<SimFaults>): Promise<void> {
        this.faults = faults

        await setSimFaults({ ...faults })
    }
}

export const sim = new SimStore()
