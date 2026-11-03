import { m } from '$lib/paraglide/messages'

/**
 * Why an update failed or rolled back, from `UPDATE_STATUS`.
 *
 * @param error The `error` code.
 * @param detail The camera or stream that regressed, for codes 11 and 12.
 */
export function updateErrorText(error: number, detail: number): string {
    switch (error) {
        case 1:
            return m.update_error_timeout()
        case 2:
            return m.update_error_token()
        case 3:
            return m.update_error_length()
        case 4:
            return m.update_error_sha()
        case 5:
            return m.update_error_image()
        case 6:
            return m.update_error_flash()
        case 7:
            return m.update_error_cancelled()
        case 8:
            return m.update_error_ag32_images()
        case 9:
            return m.update_error_ag32_programming()
        case 10:
            return m.update_error_ag32_paired()
        case 11:
            return m.update_error_camera({ camera: detail })
        case 12:
            return m.update_error_capture({ stream: detail })
        case 13:
            return m.update_error_wifi()
        case 14:
            return m.update_error_self_test_timeout()
        case 15:
            return m.update_error_reset()
        default:
            return m.update_error_other({ error })
    }
}

/**
 * The last fault of `DEVICE_INFO`.
 *
 * @param fault The fault code.
 */
export function faultText(fault: number): string {
    switch (fault) {
        case 0:
            return m.fault_none()
        case 1:
            return m.fault_crash_loop()
        case 2:
            return m.fault_wifi()
        case 3:
            return m.fault_ag32_unreachable()
        case 4:
            return m.fault_ag32_programming()
        case 5:
            return m.fault_camera()
        case 6:
            return m.fault_capture_loop()
        case 7:
            return m.fault_no_credentials()
        case 8:
            return m.fault_panic()
        case 9:
            return m.fault_watchdog()
        case 10:
            return m.fault_brownout()
        default:
            return m.fault_other({ fault })
    }
}

/**
 * The reset reason of `DEVICE_INFO`, an `esp_reset_reason_t` value.
 *
 * @param reason The value.
 */
export function resetText(reason: number): string {
    switch (reason) {
        case 1:
            return m.reset_power_on()
        case 2:
            return m.reset_external()
        case 3:
            return m.reset_software()
        case 4:
            return m.reset_panic()
        case 5:
        case 6:
        case 7:
            return m.reset_watchdog()
        case 8:
            return m.reset_deep_sleep()
        case 9:
            return m.reset_brownout()
        default:
            return m.reset_other({ reason })
    }
}
