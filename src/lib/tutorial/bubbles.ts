import type { TutorialContext } from './steps'

/** What the tutorial can point at or keep lit. The element registers itself while it is on screen; see `targets.ts`. */
export type TourTarget =
    | 'deviceList'
    | 'deviceSearch'
    | 'deviceSetup'
    | 'devicePair'
    | 'deviceKey'
    | 'deviceKeyNote'
    | 'deviceKeySubmit'
    | 'deviceConnect'
    | 'captureStart'
    | `crop${number}`
    | 'cropLed'
    | 'cropStage'
    | 'cropTools'
    | 'cropModel'
    | 'cropPictures'
    | 'cropSave'
    | `picture${number}`
    | 'cameraSettings'
    | 'eyeModel'
    | 'eyeDownload'
    | 'eyeImport'
    | 'eyeKind'
    | 'eyeFile'
    | 'faceImport'
    | 'eyeGuide'
    | 'faceGuide'
    | 'fileGuide'
    | `item:${string}`
    | `auto:${string}`
    | 'output'

/** What the user does with the target. A pointer shows it, except for typing and looking. */
export type Gesture = 'press' | 'type' | 'adjust' | 'drag' | 'look'

/** One instruction of a step. Its texts are localized, so call them while rendering; `**` marks what stands out. */
export interface Bubble {
    target: TourTarget
    gesture: Gesture
    /** What to do, short enough to take in at a glance. */
    title: () => string
    /** What helps with it, in a sentence or two. */
    detail?: (context: TutorialContext) => string
    /** What else stays lit and can be used, since the instruction needs it. */
    lit?: readonly TourTarget[]
    /** What stays lit instead in a window where the words would lie on some of that. Left out where all of it is needed. */
    litLess?: readonly TourTarget[]
    /** Whether the user still has to do it; left out where the target only shows while that is so. */
    when?: (context: TutorialContext) => boolean
    /** One of a row the user reads through with Next, since the app cannot tell when each is done. */
    row?: string
    /** In a row, whether it is time for Next; left out where the app cannot tell. */
    ready?: (context: TutorialContext) => boolean
    /**
     * On the last of a row: the user may use the whole dialog instead of reading on. `title` is what it says then, and
     * `early` whether that is offered from the first of the row on, as to someone who has been through it.
     */
    free?: { title: () => string; early: (context: TutorialContext) => boolean }
    /** Worth doing once the step is finished, but not needed for it, so Next passes it. */
    extra?: boolean
}

/** The instruction to show. */
export interface ShownBubble {
    target: TourTarget
    gesture: Gesture
    title: () => string
    detail: (() => string) | null
    lit: readonly TourTarget[]
    /** What stays lit instead where the words have no place otherwise, if anything may go dark. */
    litLess: readonly TourTarget[] | null
    /** Where it is in its row; null for one that goes by itself. */
    place: { index: number; count: number } | null
    /** Whether Next is what to press now, where there is one. */
    ready: boolean
    /** Whether the user may use the whole dialog from here on, or does so already. */
    free: 'offered' | 'on' | null
    extra: boolean
}

/**
 * Choose what to point at now: the first bubble of the step whose target is on screen and that still has to be done.
 *
 * @param bubbles The step's bubbles, the ones inside a dialog before those that lead to it.
 * @param context What the steps look at.
 * @param onScreen The targets on screen.
 * @param read How far the user has read in a row.
 * @param free Whether they use the whole dialog instead of reading on, where a row allows it.
 */
export function pickBubble(
    bubbles: readonly Bubble[],
    context: TutorialContext,
    onScreen: { has: (target: TourTarget) => boolean },
    read: number,
    free = false
): ShownBubble | null {
    const open = bubbles.filter(bubble => onScreen.has(bubble.target) && (bubble.when?.(context) ?? true))
    if (open.length === 0) return null

    const { row } = open[0]
    if (row === undefined) return shown(open[0], context, null)

    const inRow = open.filter(bubble => bubble.row === row)
    const last = inRow.length - 1
    const end = inRow[last]

    if (free && end.free) {
        const place = { index: last, count: inRow.length }

        return { ...shown(end, context, place), title: end.free.title, detail: null, free: 'on' }
    }

    const index = Math.min(read, last)
    const offered = end.free !== undefined && (index === last || end.free.early(context))

    return { ...shown(inRow[index], context, { index, count: inRow.length }), free: offered ? 'offered' : null }
}

function shown(
    { target, gesture, title, detail, lit, litLess, ready, extra }: Bubble,
    context: TutorialContext,
    place: ShownBubble['place']
): ShownBubble {
    return {
        target,
        gesture,
        title,
        detail: detail ? () => detail(context) : null,
        lit: lit ?? [],
        litLess: litLess ?? null,
        place,
        ready: ready?.(context) ?? true,
        free: null,
        extra: extra ?? false
    }
}
