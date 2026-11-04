import { m } from '$lib/paraglide/messages'

/**
 * The name of a `WIFI_BAND` value.
 *
 * @param band The value.
 */
export function bandName(band: number): string {
    return band === 0 ? '5 GHz' : band === 1 ? '2.4 GHz' : m.config_wifi_band_both()
}
