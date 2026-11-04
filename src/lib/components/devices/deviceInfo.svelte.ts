import { getDeviceInfo } from '$lib/api/commands'
import type { DeviceInfoView } from '$lib/api/types'
import { Action } from '$lib/state/action.svelte'

/**
 * `DEVICE_INFO` of the connected device. The page holds it, so it is read once per connection and not each time the
 * Firmware tab opens.
 */
export class DeviceInfo {
    value = $state.raw<DeviceInfoView | null>(null)
    readonly load = new Action()

    // A request asked for while another runs goes out after it, since the answer on its way may be too old.
    private again = false

    // An answer that began before a reset belongs to the device before it.
    private generation = 0

    /** Read the information; a failure leaves the old values and shows in `load.error`. */
    async refresh(): Promise<void> {
        if (this.load.pending) {
            this.again = true

            return
        }

        const generation = this.generation
        const result = await this.load.run(getDeviceInfo)

        if (generation === this.generation) this.value = result ?? this.value

        if (this.again) {
            this.again = false
            void this.refresh()
        }
    }

    /** Forget what the last device reported. */
    reset(): void {
        this.generation++
        this.value = null
    }
}
