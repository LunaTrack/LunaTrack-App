import type { JobKind, JobPhase } from '$lib/api/types'
import { m } from '$lib/paraglide/messages'

/** What a step of a guided calibration asks for. */
export interface GuideCard {
    title: string
    text: string
}

/** A step of the eyelid calibration; each is one phase of its job. */
export type EyelidPhase = Extract<JobPhase, 'keepOpen' | 'closeEyes' | 'openWide'>

/** The eyelid calibration's steps in order, as `crates/calib/src/jobs.rs` runs them. */
const EYELID_STEPS: readonly EyelidPhase[] = ['keepOpen', 'closeEyes', 'openWide']

/** The gaze calibration's steps in order, as `src-tauri/src/vr_calibration.rs` runs them. */
const GAZE_STEPS: readonly JobKind[] = ['recenter', 'lookAround', 'gazeDots', 'gazeCheck']

/*
 * Messages are plain functions, not reactive: call these while rendering, inside the keyed locale block.
 */

/**
 * What a step of the eyelid calibration asks for.
 *
 * @param phase The step.
 */
export function eyelidCard(phase: EyelidPhase): GuideCard {
    switch (phase) {
        case 'keepOpen':
            return { title: m.calib_guide_keep_open_title(), text: m.calib_guide_keep_open_text() }
        case 'closeEyes':
            return { title: m.calib_guide_close_title(), text: m.calib_guide_close_text() }
        case 'openWide':
            return { title: m.calib_guide_wide_title(), text: m.calib_guide_wide_text() }
    }
}

/**
 * What a step of the gaze calibration in the headset asks for.
 *
 * @param kind What the step does.
 */
export function gazeCard(kind: JobKind): GuideCard {
    switch (kind) {
        case 'recenter':
            return { title: m.calib_guide_recenter_title(), text: m.calib_guide_recenter_text() }
        case 'lookAround':
            return { title: m.calib_guide_look_around_title(), text: m.calib_guide_look_around_text() }
        case 'gazeCheck':
            return { title: m.calib_guide_check_title(), text: m.calib_guide_check_text() }
        default:
            return { title: m.calib_guide_dots_title(), text: m.calib_guide_dots_text() }
    }
}

/**
 * The cards of a calibration that goes step by step in the headset, one per step.
 *
 * @param kind The calibration.
 */
export function guideCards(kind: 'auto' | 'eyelid'): GuideCard[] {
    return kind === 'eyelid' ? EYELID_STEPS.map(eyelidCard) : GAZE_STEPS.map(gazeCard)
}
