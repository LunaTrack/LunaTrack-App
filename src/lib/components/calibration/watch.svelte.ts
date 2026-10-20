import { calibration } from '$lib/state/calibration.svelte'

/**
 * Watch an item for as long as the calling component lives, and again when the item changes.
 * Call it while the component initializes.
 *
 * @param item Gives the item id, or undefined while it is not known (nothing is watched then).
 * @returns The state of the watch; `error` is the message if it could not start.
 */
export function watchItem(item: () => string | undefined): { readonly error: string | null } {
    let error = $state<string | null>(null)

    $effect(() => {
        const id = item()
        if (!id) return

        let current = true

        calibration.watch(id).then(message => {
            if (current) error = message
        })

        return () => {
            current = false
            void calibration.unwatch()
        }
    })

    return {
        get error() {
            return error
        }
    }
}
