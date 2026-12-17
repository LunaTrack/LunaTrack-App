import { m } from '$lib/paraglide/messages'
import { bandWatch } from '$lib/state/bandWatch.svelte'
import { TARGET_GLOBAL } from '$lib/state/config'
import { config, ConfigDraft } from '$lib/state/config.svelte'
import type { ConfigError } from '$lib/api/types'
import { DP, txPowerLimit } from '../settings/params'

/**
 * The device parameter form: one draft for the Configuration and the Wi-Fi tabs, with the one Save that covers both.
 * The page holds it, since a tab's content is gone when the tab changes and its unsaved edits must not be.
 *
 * Save applies and then saves on the device: these settings are the device's own, and they change rarely, so a
 * separate Apply only left them to be lost at the next restart.
 */
export class DeviceForm {
    readonly store = config.device
    readonly draft = new ConfigDraft(config.device)

    /** The question to ask before applying, if the edits change the band: that drops the connection. */
    get applyConfirm(): string | null {
        return this.draft.edited(DP.WIFI_BAND, TARGET_GLOBAL) ? m.config_wifi_band_confirm() : null
    }

    /** Choose a band, lowering a power it does not allow: the device's reply to a band alone would not say so. */
    editBand(band: number): void {
        this.draft.edit(DP.WIFI_BAND, TARGET_GLOBAL, band)

        if (this.draft.numeric(DP.WIFI_TX_POWER, TARGET_GLOBAL) > txPowerLimit(band)) {
            this.draft.edit(DP.WIFI_TX_POWER, TARGET_GLOBAL, txPowerLimit(band))
        }
    }

    /**
     * Apply and save on the device. A band change is saved only once the device answers on the new band: saved at once,
     * a band the PC cannot reach would stay after the device's own fallback.
     */
    apply = async (): Promise<ConfigError | null> => {
        const to = this.draft.edited(DP.WIFI_BAND, TARGET_GLOBAL) ? this.draft.numeric(DP.WIFI_BAND, TARGET_GLOBAL) : null
        const from = this.store.numeric(DP.WIFI_BAND, TARGET_GLOBAL)

        const failure = await this.draft.apply()
        if (failure !== null) return failure

        if (to === null) return this.store.save([])

        void bandWatch.begin(from, to).then(() => {
            if (bandWatch.change?.phase === 'switched') void this.store.save([])
        })

        return null
    }
}
