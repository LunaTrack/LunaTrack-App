import { m } from '$lib/paraglide/messages'
import { bandWatch, type BandPhase } from '$lib/state/bandWatch.svelte'
import { TARGET_GLOBAL } from '$lib/state/config'
import { config, ConfigDraft } from '$lib/state/config.svelte'
import { toasts } from '$lib/state/toast.svelte'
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
     * Whether values are in effect that the device would lose at its next start, after a save that failed. Not while a
     * band change is under way: the new band must not be saved before the device has answered on it.
     */
    get unsaved(): boolean {
        return bandWatch.change?.phase !== 'waiting' && !this.store.saving && this.store.hasUnsaved()
    }

    /**
     * Apply and save on the device; without edits, only save what is in effect.
     *
     * A band change drops the connection, so everything else is applied and saved before it. The band itself is saved
     * only once the device has answered: saved at once, a band the PC cannot reach would stay after the device's own
     * fallback.
     */
    apply = async (): Promise<ConfigError | null> => {
        if (!this.draft.edited(DP.WIFI_BAND, TARGET_GLOBAL)) return (await this.draft.apply()) ?? (await this.save())

        const from = this.store.numeric(DP.WIFI_BAND, TARGET_GLOBAL)
        const to = this.draft.numeric(DP.WIFI_BAND, TARGET_GLOBAL)

        // The power goes along with the band, which limits it.
        const others = await this.draft.apply(item => item.param !== DP.WIFI_BAND && item.param !== DP.WIFI_TX_POWER)
        if (others !== null) return others

        if (this.store.hasUnsaved()) {
            const failure = await this.store.save([])
            if (failure !== null) return failure
        }

        const failure = await this.draft.apply()
        if (failure !== null) return failure

        void bandWatch.begin(from, to).then(phase => this.saveBand(phase))

        return null
    }

    /** Save on the device what is in effect, and say so. */
    private async save(): Promise<ConfigError | null> {
        const failure = await this.store.save([])
        if (failure === null) toasts.info(m.config_saved())

        return failure
    }

    /** Save after a band change: the new band, or a power changed along with one that did not work. */
    private async saveBand(phase: BandPhase | null): Promise<void> {
        let failure: ConfigError | null = null

        if (phase === 'switched') failure = await this.save()
        else if (phase === 'reverted' && this.store.hasUnsaved()) failure = await this.store.save([])

        // Nobody waits for this save, and its form may be out of view.
        if (failure !== null) toasts.error(m.config_band_save_failed({ error: failure.text }))
    }
}
