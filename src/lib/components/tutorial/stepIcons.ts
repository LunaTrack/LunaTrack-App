import Box from '@lucide/svelte/icons/box'
import Crop from '@lucide/svelte/icons/crop'
import Crosshair from '@lucide/svelte/icons/crosshair'
import Flag from '@lucide/svelte/icons/flag'
import Link from '@lucide/svelte/icons/link'
import Send from '@lucide/svelte/icons/send'
import Video from '@lucide/svelte/icons/video'
import type { StepId } from '$lib/tutorial/steps'

/** The picture of each step, in the row of icons and on the screen that opens it. */
export const STEP_ICONS: Record<StepId, typeof Link> = {
    connect: Link,
    capture: Video,
    cameras: Crop,
    models: Box,
    calibrate: Crosshair,
    output: Send,
    finish: Flag
}
