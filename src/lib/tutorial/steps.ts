import type { JobKind, SessionView, StatsView, TrackingState, TutorialMark } from '../api/types'
import { m } from '$lib/paraglide/messages'
import { captureOf } from '../state/config'

/** What the steps look at to tell whether they are finished. */
export interface TutorialContext {
    session: SessionView | null
    stats: StatsView | null
    tracking: TrackingState | null
    /** The calibration jobs that ended well since the tutorial started. */
    calibrated: ReadonlySet<JobKind>
}

/** One step of the tutorial, after the tracker itself is set up. */
export interface TutorialStep {
    /** Kept in the settings, so it must not change. */
    id: string
    /** Where the step happens; null for the last one, which only says goodbye. */
    href: string | null
    /** The pages that count as being there, when that is more than `href`: this path and everything below it. */
    section?: string
    /** Localized texts; call while rendering, since messages are not reactive. */
    label: () => string
    text: () => string
    /** Whether the app sees that the step is finished; left out where only the user can tell. */
    done?: (context: TutorialContext) => boolean
    /** Next does not wait for `done`, since the step may have been finished before the tutorial. */
    optional?: boolean
}

export const TUTORIAL_STEPS: readonly TutorialStep[] = [
    {
        id: 'connect',
        href: '/devices',
        label: () => m.tutorial_connect(),
        text: () => m.tutorial_connect_text(),
        done: ({ session }) => captureOf(session) !== null
    },
    {
        id: 'capture',
        href: '/tracking',
        label: () => m.tutorial_capture(),
        text: () => m.tutorial_capture_text(),
        // Running alone is not enough: the pictures must arrive too
        done: ({ session, stats }) =>
            captureOf(session) === 'running' && stats !== null && stats.streams.some(stream => stream.decodeFps > 0)
    },
    {
        id: 'cameras',
        href: '/tracking',
        label: () => m.tutorial_cameras(),
        text: () => m.tutorial_cameras_text()
    },
    {
        id: 'models',
        href: '/settings/tracking',
        label: () => m.tutorial_models(),
        text: () => m.tutorial_models_text(),
        // The face model may come later; the eyes are what the next step calibrates
        done: ({ tracking }) => tracking?.eye.state === 'running'
    },
    {
        id: 'calibrate',
        href: '/calibration/gaze',
        section: '/calibration',
        label: () => m.tutorial_calibrate(),
        text: () => m.tutorial_calibrate_text(),
        done: ({ calibrated }) => calibrated.has('gazeAuto') && calibrated.has('eyelid'),
        optional: true
    },
    {
        id: 'output',
        href: '/settings/tracking',
        label: () => m.tutorial_output(),
        text: () => m.tutorial_output_text(),
        done: ({ tracking }) => tracking?.outputStatus.sending === true
    },
    {
        id: 'finish',
        href: null,
        label: () => m.tutorial_finish(),
        text: () => m.tutorial_finish_text()
    }
]

/**
 * Find where a step is in the list.
 *
 * @param id A step's id, from the settings.
 * @returns Its index; the first step for an id this version does not know.
 */
export function stepIndexOf(id: string): number {
    return Math.max(
        0,
        TUTORIAL_STEPS.findIndex(step => step.id === id)
    )
}

/**
 * Whether a path is where a step happens.
 *
 * @param step The step.
 * @param pathname The current path.
 */
export function isAtStep(step: TutorialStep, pathname: string): boolean {
    const section = step.section ?? step.href

    return section === null || pathname === section || pathname.startsWith(`${section}/`)
}

/** How the list shows a step. */
export type StepState = 'current' | 'done' | 'skipped' | 'open'

/**
 * How the list shows each step. What the app sees now counts more than how the user left a step, so a step that was
 * skipped and finished later is done.
 *
 * @param current Index of the step that is shown.
 * @param marks How the steps left behind ended.
 * @param context What the steps look at.
 */
export function stepStates(
    current: number,
    marks: Readonly<Record<string, TutorialMark>>,
    context: TutorialContext
): StepState[] {
    return TUTORIAL_STEPS.map((step, index) => {
        if (index === current) return 'current'
        if (step.done?.(context)) return 'done'

        return marks[step.id] ?? 'open'
    })
}
