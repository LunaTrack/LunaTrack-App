/** The cameras whose rows the device's drift watchdog has lengthened, which may have cost them frame rate. */
class CameraTiming {
    private cameras = $state.raw<ReadonlySet<number>>(new Set())

    /** Whether the watchdog added timing margin to a camera since the notice was last cleared. */
    has(camera: number): boolean {
        return this.cameras.has(camera)
    }

    /** Note that a camera got more timing margin. */
    add(camera: number): void {
        if (!this.cameras.has(camera)) this.cameras = new Set(this.cameras).add(camera)
    }

    /** Forget all notices: the device rebooted or the connection or the device changed, so the margin no longer holds. */
    clear(): void {
        if (this.cameras.size > 0) this.cameras = new Set()
    }
}

/** The cameras with extra timing margin. */
export const cameraTiming = new CameraTiming()
