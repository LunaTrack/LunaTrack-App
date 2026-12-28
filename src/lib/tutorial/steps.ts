import type { JobKind, SessionView, StatsView, TrackingState, TutorialMark } from '../api/types'
import { m } from '$lib/paraglide/messages'
import type { GuideId } from '../guides'
import { captureOf } from '../state/config'
import { kindsOfSlot } from '../state/tracking'
import type { Bubble, TourTarget } from './bubbles'

/** What the steps look at to tell whether they are finished. */
export interface TutorialContext {
    session: SessionView | null
    stats: StatsView | null
    tracking: TrackingState | null
    /** The cameras whose crop was saved since the step was opened. */
    cropped: ReadonlySet<number>
    /** Whether the camera in the crop window has its IR LED on. */
    ledOn: boolean
    /** The calibration jobs that ended well since the tutorial started. */
    calibrated: ReadonlySet<JobKind>
}

/** The names of camera streams 0 to 2. */
const CAMERAS = [() => m.tracking_left_eye(), () => m.tracking_right_eye(), () => m.tracking_lower_face()]

/** The ids are kept in the settings, so they must not change. */
export type StepId = 'connect' | 'capture' | 'cameras' | 'models' | 'calibrate' | 'output' | 'finish'

/** One step of the tutorial, after the tracker itself is set up. */
export interface TutorialStep {
    id: StepId
    /** Where the step happens; null for the last one, which only says goodbye. */
    href: string | null
    /** The pages that count as being there, when that is more than `href`: this path and everything below it. */
    section?: string
    /** Localized texts; call while rendering, since messages are not reactive. `text` is one line with what it is for. */
    label: () => string
    text: () => string
    /** Whether the app sees that the step is finished; left out for the last one, which has nothing to do. */
    done?: (context: TutorialContext) => boolean
    /** The parts the step is made of, and how many of them are done, for the bar under its name. */
    parts?: { count: number; done: (context: TutorialContext) => number }
    /** What else to know before it starts. */
    note?: () => string
    /** What to read for it, such as where to get the files it needs. */
    guide?: GuideId
    /** The app cannot tell whether it was done before the tutorial, so the user may say that it was. */
    already?: boolean
    /** Why the step needs SteamVR, and whether it still does. Without SteamVR the step can only be passed over. */
    vr?: { reason: () => string; needed: (context: TutorialContext) => boolean }
    /** What to point at on the page, the ones inside a dialog before those that lead to it. */
    bubbles?: readonly Bubble[]
}

/** The calibrations of the eyes. */
const EYE_JOBS: readonly JobKind[] = ['gazeAuto', 'eyelid']

/** Whether they ended well. */
const eyesCalibrated = ({ calibrated }: TutorialContext) => EYE_JOBS.every(job => calibrated.has(job))

/** Whether the crop of every camera was saved. */
const allCropped = ({ cropped }: TutorialContext) => cropped.size >= CAMERAS.length

/** Whether an eye model is there to choose. */
const hasEyeModel = ({ tracking }: TutorialContext) =>
    tracking?.models.some(model => kindsOfSlot('eye').includes(model.kind)) === true

export const TUTORIAL_STEPS: readonly TutorialStep[] = [
    {
        id: 'connect',
        href: '/devices',
        label: () => m.tutorial_connect(),
        text: () => m.tutorial_connect_text(),
        done: ({ session }) => captureOf(session) !== null,
        bubbles: [
            {
                target: 'deviceKey',
                gesture: 'type',
                title: () => m.tour_device_key_title(),
                detail: () => m.tour_device_key_detail(),
                lit: ['deviceKeyNote', 'deviceKeySubmit']
            },
            {
                target: 'devicePair',
                gesture: 'press',
                title: () => m.tour_device_pair_title(),
                detail: () => m.tour_device_pair_detail(),
                lit: ['deviceList']
            },
            {
                target: 'deviceConnect',
                gesture: 'press',
                title: () => m.tour_device_connect_title(),
                detail: () => m.tour_device_connect_detail(),
                lit: ['deviceList'],
                when: ({ session }) => session?.state.kind !== 'connecting'
            },
            {
                target: 'deviceSetup',
                gesture: 'press',
                title: () => m.tour_device_setup_title(),
                detail: () => m.tour_device_setup_detail(),
                lit: ['deviceSearch']
            }
        ]
    },
    {
        id: 'capture',
        href: '/tracking',
        label: () => m.tutorial_capture(),
        text: () => m.tutorial_capture_text(),
        // Running alone is not enough: the pictures must arrive too
        done: ({ session, stats }) =>
            captureOf(session) === 'running' && stats !== null && stats.streams.some(stream => stream.decodeFps > 0),
        bubbles: [
            {
                target: 'captureStart',
                gesture: 'press',
                title: () => m.tour_capture_start_title(),
                detail: () => m.tour_capture_start_detail(),
                when: ({ session }) => captureOf(session) === 'stopped'
            }
        ]
    },
    {
        id: 'cameras',
        href: '/tracking',
        label: () => m.tutorial_cameras(),
        text: () => m.tutorial_cameras_text(),
        done: allCropped,
        parts: { count: CAMERAS.length, done: ({ cropped }) => cropped.size },
        already: true,
        vr: { reason: () => m.tutorial_cameras_vr(), needed: context => !allCropped(context) },
        bubbles: [
            // The LED comes first, since nothing shows in the crop window before it is on
            {
                target: 'cropLed',
                row: 'crop',
                gesture: 'adjust',
                title: () => m.tour_crop_led_title(),
                detail: () => m.tour_crop_led_detail(),
                lit: ['cropStage', 'cropModel'],
                ready: ({ ledOn }) => ledOn
            },
            {
                target: 'cropFlips',
                row: 'crop',
                gesture: 'look',
                title: () => m.tour_crop_flips_title(),
                detail: () => m.tour_crop_flips_detail(),
                lit: ['cropStage', 'cropModel']
            },
            {
                target: 'cropStage',
                row: 'crop',
                gesture: 'drag',
                title: () => m.tour_crop_stage_title(),
                detail: () => m.tour_crop_stage_detail(),
                lit: ['cropTools', 'cropModel']
            },
            {
                target: 'cropModel',
                row: 'crop',
                gesture: 'look',
                title: () => m.tour_crop_model_title(),
                detail: () => m.tour_crop_model_detail(),
                lit: ['cropStage', 'cropTools']
            },
            {
                target: 'cropSave',
                row: 'crop',
                gesture: 'press',
                title: () => m.tour_crop_save_title(),
                detail: ({ cropped }) =>
                    cropped.size < CAMERAS.length - 1 ? m.tour_crop_save_detail() : m.tour_crop_save_last_detail(),
                lit: ['cropStage', 'cropTools', 'cropModel'],
                // The second and third camera go like the first
                free: { title: () => m.tour_crop_free_title(), early: ({ cropped }) => cropped.size > 0 }
            },
            ...CAMERAS.map((name, camera): Bubble => ({
                target: `crop${camera}`,
                gesture: 'press',
                title: () => m.tour_crop_open_title({ camera: name() }),
                detail: () => m.tour_crop_open_detail(),
                when: ({ cropped }) => !cropped.has(camera)
            })),
            // Good as they are for most, so this only says where they are. The pictures show what a change does.
            {
                target: 'cameraSettings',
                gesture: 'look',
                title: () => m.tour_camera_settings_title(),
                detail: () => m.tour_camera_settings_detail(),
                lit: CAMERAS.map((_, camera): TourTarget => `picture${camera}`),
                when: allCropped,
                extra: true
            }
        ]
    },
    {
        id: 'models',
        href: '/settings/tracking',
        label: () => m.tutorial_models(),
        text: () => m.tutorial_models_text(),
        guide: 'models',
        // The face model may come later; the eyes are what the next step calibrates
        done: ({ tracking }) => tracking?.eye.state === 'running',
        bubbles: [
            {
                target: 'eyeFile',
                gesture: 'press',
                title: () => m.tour_eye_file_title(),
                detail: () => m.tour_eye_file_detail(),
                lit: ['eyeKind', 'fileGuide']
            },
            {
                target: 'eyeModel',
                gesture: 'press',
                title: () => m.tour_eye_model_title(),
                when: context => hasEyeModel(context) && context.tracking?.eye.modelId === null
            },
            {
                target: 'eyeImport',
                gesture: 'press',
                title: () => m.tour_eye_import_title(),
                detail: () => m.tour_eye_import_detail(),
                lit: ['eyeGuide'],
                when: context => !hasEyeModel(context)
            },
            {
                target: 'faceImport',
                gesture: 'press',
                title: () => m.tour_face_import_title(),
                detail: () => m.tour_face_import_detail(),
                lit: ['faceGuide'],
                when: ({ tracking }) => tracking?.eye.state === 'running' && tracking.face.modelId === null,
                extra: true
            }
        ]
    },
    {
        id: 'calibrate',
        href: '/calibration/gaze',
        section: '/calibration',
        label: () => m.tutorial_calibrate(),
        text: () => m.tutorial_calibrate_text(),
        done: eyesCalibrated,
        parts: { count: EYE_JOBS.length, done: ({ calibrated }) => EYE_JOBS.filter(job => calibrated.has(job)).length },
        vr: { reason: () => m.tutorial_calibrate_vr(), needed: context => !eyesCalibrated(context) },
        // The button of an item is on screen only with its page, so the list leads there
        bubbles: [
            {
                target: 'auto:gaze',
                gesture: 'press',
                title: () => m.tour_auto_title(),
                detail: () => m.tour_gaze_auto_detail(),
                when: ({ calibrated }) => !calibrated.has('gazeAuto')
            },
            {
                target: 'item:gaze',
                gesture: 'press',
                title: () => m.tour_gaze_item_title(),
                when: ({ calibrated }) => !calibrated.has('gazeAuto')
            },
            {
                target: 'auto:eyelid',
                gesture: 'press',
                title: () => m.tour_auto_title(),
                detail: () => m.tour_eyelid_auto_detail(),
                when: ({ calibrated }) => !calibrated.has('eyelid')
            },
            {
                target: 'item:eyelid',
                gesture: 'press',
                title: () => m.tour_eyelid_item_title(),
                when: ({ calibrated }) => !calibrated.has('eyelid')
            }
        ]
    },
    {
        id: 'output',
        href: '/settings/tracking',
        label: () => m.tutorial_output(),
        text: () => m.tutorial_output_text(),
        // The switch and not what it sends, since nothing goes out while the models were skipped
        done: ({ tracking }) => tracking?.output.enabled === true,
        note: () => m.tutorial_output_note(),
        guide: 'vrcft',
        bubbles: [
            {
                target: 'output',
                gesture: 'press',
                title: () => m.tour_output_title(),
                detail: () => m.tour_output_detail(),
                when: ({ tracking }) => tracking?.output.enabled === false
            }
        ]
    },
    {
        id: 'finish',
        href: null,
        label: () => m.tutorial_finish(),
        text: () => m.tutorial_finish_text()
    }
]

/**
 * Whether a finished step still has something worth doing.
 *
 * @param step The step.
 * @param context What the steps look at.
 */
export function hasExtra(step: TutorialStep, context: TutorialContext): boolean {
    return step.bubbles?.some(bubble => bubble.extra === true && (bubble.when?.(context) ?? true)) === true
}

/**
 * Find the step to go on with: the next one the user has not been at. One that was done or skipped before stays behind
 * them, so someone who goes back for a skipped step returns to where they were.
 *
 * @param index The step they come from.
 * @param marks How the steps left behind ended.
 */
export function stepAfter(index: number, marks: Readonly<Record<string, TutorialMark>>): number {
    const next = TUTORIAL_STEPS.findIndex((step, other) => other > index && marks[step.id] === undefined)

    return next < 0 ? TUTORIAL_STEPS.length - 1 : next
}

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

/** How the row of icons shows a step. */
export type StepState = 'current' | 'done' | 'skipped' | 'open'

/**
 * How the row of icons shows each step. What the app sees now counts more than how the user left a step, so a step that was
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
