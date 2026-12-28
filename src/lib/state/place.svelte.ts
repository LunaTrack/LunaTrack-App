/**
 * Where the user was on each page. A page is gone as soon as another one opens, so what it should come back to is kept here,
 * until the app closes.
 */
class Places {
    /** The device picked on Devices; null for the default, which is the connected one. */
    device = $state<string | null>(null)

    /** The open tab of the device. */
    deviceTab = $state('overview')

    /** The camera whose settings Tracking shows; null for the ones every camera shares. */
    camera = $state<number | null>(null)

    /** The open sections of a camera's settings. The frame rate and exposure are worth a look first. */
    cameraSections = $state({ frameRate: true, exposure: true, image: false, sensor: false })

    /** The item Calibration shows, once one was. */
    item = $state<string | null>(null)

    /** The section Settings shows, once one was. */
    section = $state<string | null>(null)
}

export const place = new Places()
