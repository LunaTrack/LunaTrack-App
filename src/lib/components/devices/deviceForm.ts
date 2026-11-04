import { m } from '$lib/paraglide/messages'
import { bandWatch } from '$lib/state/bandWatch.svelte'
import { TARGET_GLOBAL } from '$lib/state/config'
import { config, ConfigDraft } from '$lib/state/config.svelte'
import type { ConfigError } from '$lib/api/types'
import { DP, txPowerLimit } from '../settings/params'

/**
 * The device parameter form: one draft for the Configuration and the Wi-Fi tabs, with the one Apply that covers both.
 * The page holds it, since a tab's content is gone when the tab changes and its unsaved edits must not be.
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

    /** Apply, and follow a band change, which is only over once the device answers again. */
    apply = async (): Promise<ConfigError | null> => {
        const to = this.draft.edited(DP.WIFI_BAND, TARGET_GLOBAL) ? this.draft.numeric(DP.WIFI_BAND, TARGET_GLOBAL) : null
        const from = this.store.numeric(DP.WIFI_BAND, TARGET_GLOBAL)

        const failure = await this.draft.apply()

        if (failure === null && to !== null) void bandWatch.begin(from, to)

        return failure
    }
}
